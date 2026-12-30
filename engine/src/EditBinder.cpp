// SPDX-License-Identifier: GPL-3.0-or-later
#include "EditBinder.h"
#include "PluginWatch.h"
#include "BuiltInPlugins.h"
#include <algorithm>
#include <optional>
#include "ClipGainPlugin.h"
#include "DspPlugin.h"
#include "GainPlugin.h"
#include "InstrumentPlugin.h"
#include "MatchPlugin.h"
#include "MonoPlugin.h"
#include "SeamPlugin.h"

namespace te = tracktion;

namespace bl
{

std::unique_ptr<te::Edit> createBindableEdit (te::Engine& engine)
{
    te::Edit::Options options { engine, te::createEmptyEdit (engine), te::ProjectItemID::createNewID (0) };
    options.numAudioTracks = 0;
    options.numUndoLevelsToStore = 0; // undo lives in the CRDT (per user), not in the Edit
    return te::Edit::createEdit (std::move (options));
}

EditBinder::EditBinder (te::Edit& e) : edit (e)
{
    isWindowOpen = [] (te::Plugin& p) { return p.windowState != nullptr && p.windowState->isWindowShowing(); };
    // Tracktion keeps the setting moved last for its MIDI learning, and says
    // when there's a new one.
    auto& moved = edit.getParameterChangeHandler();
    moved.setParameterLearnActive (true);
    moved.addChangeListener (this);
}

EditBinder::~EditBinder()
{
    onHand = nullptr;
    watches.clear();
    auto& moved = edit.getParameterChangeHandler();
    moved.removeChangeListener (this);
    moved.setParameterLearnActive (false);
}

void EditBinder::changeListenerCallback (juce::ChangeBroadcaster*)
{
    const auto param = edit.getParameterChangeHandler().getPendingParam (true);
    auto* plugin = param != nullptr ? param->getPlugin() : nullptr;
    // One that follows a lane may say so itself, as if it had been moved.
    if (plugin == nullptr || onTouched == nullptr || ! isWindowOpen (*plugin)
        || param->getCurve().getNumPoints() > 0 || ! reallyMoved (*plugin, *param))
        return;
    juce::String node;
    int slot = 0;
    forEachKept ([&] (const juce::String& id, int at, const Slot& s)
    {
        if (s.plugin.get() == plugin)
        {
            node = id;
            slot = at;
        }
    });
    if (node.isNotEmpty())
        onTouched (node, slot, param->paramID, param->getCurrentValue());
}

bool EditBinder::reallyMoved (te::Plugin& p, const te::AutomatableParameter& moved)
{
    const auto all = p.getAutomatableParameters();
    auto& seen = seenAt[p.itemID];
    const bool first = seen.size() != (size_t) all.size();
    seen.resize ((size_t) all.size());
    bool yes = first;
    for (int i = 0; i < all.size(); ++i)
    {
        const auto now = all[i]->getCurrentValue();
        if (all[i] == &moved && now != seen[(size_t) i])
            yes = true;
        seen[(size_t) i] = now;
    }
    return yes;
}

std::vector<EditBinder::Setting> EditBinder::pluginSettings (const juce::String& nodeId, int slot) const
{
    std::vector<Setting> out;
    if (auto* p = keptPlugin (nodeId, slot))
        for (auto* a : p->getAutomatableParameters())
            if (out.size() < 4096)
                out.push_back ({ a->paramID, a->getParameterName() });
    return out;
}

static te::PluginList* pluginListFor (te::Track& t)
{
    if (auto at = dynamic_cast<te::AudioTrack*> (&t))  return &at->pluginList;
    if (auto ft = dynamic_cast<te::FolderTrack*> (&t)) return &ft->pluginList;
    return nullptr;
}

static bool isFader (te::Plugin* p)
{
    auto* g = dynamic_cast<GainPlugin*> (p);
    return g != nullptr && g->getRole() == GainPlugin::Role::fader;
}

juce::File EditBinder::clickSoundFile (bool big, float db)
{
    const auto hundredths = juce::roundToInt (db * 100.0f);
    return juce::File::getSpecialLocation (juce::File::tempDirectory)
        .getChildFile ("backline-click")
        .getChildFile (juce::String (big ? "big" : "little") + "_" + juce::String (hundredths) + ".wav");
}

void EditBinder::setClickSounds (te::Engine& engine, float db)
{
    for (const bool big : { true, false })
    {
        juce::String want;
        if (std::abs (db) >= 0.05f)
        {
            const auto file = clickSoundFile (big, db);
            if (! file.existsAsFile())
            {
                // Tracktion's own sound at the new level.
                juce::WavAudioFormat wav;
                std::unique_ptr<juce::AudioFormatReader> r (wav.createReaderFor (
                    new juce::MemoryInputStream (big ? te::TracktionBinaryData::bigclick_wav : te::TracktionBinaryData::littleclick_wav,
                                                 (size_t) (big ? te::TracktionBinaryData::bigclick_wavSize : te::TracktionBinaryData::littleclick_wavSize),
                                                 false),
                    true));
                if (r == nullptr)
                    continue;
                juce::AudioBuffer<float> b ((int) r->numChannels, (int) r->lengthInSamples);
                r->read (&b, 0, b.getNumSamples(), 0, true, true);
                b.applyGain (juce::Decibels::decibelsToGain (db));
                file.getParentDirectory().createDirectory();
                juce::TemporaryFile tmp (file);
                if (auto out = std::unique_ptr<juce::AudioFormatWriter> (wav.createWriterFor (
                        tmp.getFile().createOutputStream().release(), r->sampleRate, (unsigned) b.getNumChannels(), 32, {}, 0)))
                {
                    out->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
                    out.reset();
                    tmp.overwriteTargetFileWithTemporary();
                }
            }
            if (! file.existsAsFile())
                continue;
            want = file.getFullPathName();
        }
        // Only when it changes: setting it restarts the transports.
        if (clickSound (engine, big) != want)
        {
            engine.getPropertyStorage().setProperty (big ? te::SettingID::clickTrackSampleBig
                                                         : te::SettingID::clickTrackSampleSmall, want);
            te::TransportControl::restartAllTransports (engine, false);
        }
    }
}

juce::String EditBinder::clickSound (te::Engine& engine, bool big)
{
    return engine.getPropertyStorage().getProperty (big ? te::SettingID::clickTrackSampleBig
                                                        : te::SettingID::clickTrackSampleSmall).toString();
}

/** An installed plugin by "Format:Name" (or a bare name, as for
    Stripline), from the last scan; null when this computer doesn't have it. */
static tracktion::Plugin::Ptr findInstalled (tracktion::Edit& edit, const rust::String& hostName, bool instrument)
{
    const auto want = juce::String (std::string (hostName));
    const auto format = want.containsChar (':') ? want.upToFirstOccurrenceOf (":", false, false) : juce::String();
    const auto name = want.containsChar (':') ? want.fromFirstOccurrenceOf (":", false, false) : want;
    for (const auto& d : edit.engine.getPluginManager().knownPluginList.getTypes())
        if (d.name.equalsIgnoreCase (name) && d.isInstrument == instrument && ! PluginWatch::isOff (d)
            && (format.isEmpty() || d.pluginFormatName.equalsIgnoreCase (format)))
            return edit.getPluginCache().createNewPlugin (tracktion::ExternalPlugin::xmlTypeName, d);
    return {};
}

/** A track's MIDI FX that play; bypassed ones are left out, so their
    notes pass untouched. */
static std::vector<InstrumentPlugin::MidiFx> midiFxOf (const BridgeNode& n)
{
    std::vector<InstrumentPlugin::MidiFx> fx;
    for (const auto& f : n.midi_fx)
        if (! f.bypass)
            fx.push_back ({ juce::String (std::string (f.kind)),
                            std::vector<float> (f.values.begin(), f.values.end()) });
    return fx;
}

static std::vector<BridgeModulator> modulatorsOf (const BridgeInsert& ins)
{
    return { ins.modulators.begin(), ins.modulators.end() };
}

/** MIDI FX in front of an installed instrument, or null if none play. */
static tracktion::Plugin::Ptr makeMidiFx (tracktion::Edit& edit, const BridgeNode& n, const SongClock& clock)
{
    auto fx = midiFxOf (n);
    if (fx.empty())
        return {};
    if (auto p = edit.getPluginCache().createNewPlugin (InstrumentPlugin::xmlTypeName, {}))
        if (auto* i = dynamic_cast<InstrumentPlugin*> (p.get()))
        {
            i->setupMidiOnly (std::move (fx));
            i->setClock (clock);
            return p;
        }
    return {};
}

static tracktion::Plugin::Ptr makeInstrument (tracktion::Edit& edit, const BridgeNode& n, const SongClock& clock)
{
    const auto& ins = n.instrument[0];
    if (ins.host == 2)
        return findInstalled (edit, ins.host_name, true); // its MIDI FX: makeMidiFx
    if (ins.host != 0)
        return {};
    auto fx = midiFxOf (n);
    if (auto p = edit.getPluginCache().createNewPlugin (InstrumentPlugin::xmlTypeName, {}))
        if (auto* i = dynamic_cast<InstrumentPlugin*> (p.get()))
        {
            i->setup (juce::String (std::string (ins.kind)),
                      std::vector<float> (ins.values.begin(), ins.values.end()), std::move (fx));
            i->setModulators (modulatorsOf (ins));
            i->setClock (clock);
            return p;
        }
    return {};
}

/** The settings of one of the engine's effects, on the plugin. */
static void setEngineValues (tracktion::Plugin& p, const BridgeInsert& ins)
{
    // Through the plugin's own restore, so its parameters (not just its
    // stored values) pick the settings up.
    if (auto* aw = dynamic_cast<te::AirWindowsPlugin*> (&p))
    {
        // Airwindows: one 0..1 parameter per setting, in the catalogue's
        // order (Dry/Wet left out on both sides).
        for (int k = 0; k < aw->parameters.size() && (size_t) k < ins.values.size(); ++k)
            aw->parameters[k]->setParameter (juce::jlimit (0.0f, 1.0f, ins.values[(size_t) k]),
                                             juce::dontSendNotification);
        return;
    }
    juce::ValueTree v (tracktion::IDs::PLUGIN);
    for (size_t k = 0; k < ins.ids.size() && k < ins.values.size(); ++k)
        v.setProperty (juce::Identifier (juce::String (std::string (ins.ids[k]))),
                       (double) ins.values[k], nullptr);
    p.restorePluginStateFromValueTree (v);
}

static tracktion::Plugin::Ptr makeInsert (tracktion::Edit& edit, const BridgeInsert& ins, const SongClock& clock)
{
    auto& cache = edit.getPluginCache();
    switch (ins.host)
    {
        case 0: // Backline's own
            if (auto p = cache.createNewPlugin (DspPlugin::xmlTypeName, {}))
                if (auto* d = dynamic_cast<DspPlugin*> (p.get()))
                {
                    d->setup (juce::String (std::string (ins.kind)),
                              std::vector<float> (ins.values.begin(), ins.values.end()));
                    d->setMix (ins.mix);
                    d->setMatching (ins.gain_match, ins.delta);
                    d->setModulators (modulatorsOf (ins));
                    d->setClock (clock);
                    return p;
                }
            return {};
        case 1: // one of the engine's effects: settings by state property
        {
            auto p = cache.createNewPlugin (juce::String (std::string (ins.host_name)), {});
            if (p == nullptr)
                return {};
            addMissingAutomation (*p);
            setEngineValues (*p, ins);
            return p;
        }
        case 2: // an installed plugin, when a scan has found it; not
                // installed here, the slot stays and the sound passes
            return findInstalled (edit, ins.host_name, false);
        default:
            return {};
    }
}

//==============================================================================
// Carrying the steps out (ADR-0010). What to do is decided in Rust
// (crates/bl-play/src/steps.rs); here each step is done to the live edit.
// Tracktion swaps its playback graph for a new one after a change and hands
// over what the two have in common by item id and plugin object, so the
// objects an edit doesn't touch must stay the same objects.

static bool isPlainFolder (rust::Str kind)   { return kind == "folder_stack" || kind == "vca_track"; }

template <typename PluginType>
static te::Plugin::Ptr newPlugin (te::Edit& edit)
{
    return edit.getPluginCache().createNewPlugin (PluginType::xmlTypeName, {});
}

bool EditBinder::apply (const Project& project, const AssetResolver& resolve, const std::vector<juce::String>& recording, bool mayWait)
{
    auto wanted = project.engine_song (*song);
    if (mayWait && wanted->waits())
        return true;
    if (recording.empty())
    {
        auto plan = engine_plan (*song, *wanted);
        if (plan.full && ! song->is_blank())
            note_full_rebuild (plan.why);
        carryOut (std::move (wanted), plan, resolve, false);
        project.engine_has (*song);
        return false;
    }
    rust::Vec<rust::String> ids;
    for (const auto& id : recording)
        ids.push_back (rust::String (id.toStdString()));
    auto now = engine_song_during_take (*song, *wanted, rust::Slice<const rust::String> (ids.data(), ids.size()));
    const auto left = engine_plan (*now, *wanted);
    const auto plan = engine_plan (*song, *now);
    carryOut (std::move (now), plan, resolve, true);
    return left.full || ! left.steps.empty() || settleWaits;
}

void EditBinder::rebuild (const Project& project, const AssetResolver& resolve)
{
    seenAt.clear();
    files.clear(); // a repair may have put one back in another place
    const auto nothing = engine_song_blank();
    build (project.engine_song (*nothing), resolve);
    project.engine_has (*song);
}

void EditBinder::buildApart (rust::Box<EngineSong> wanted, const AssetResolver& resolve)
{
    build (std::move (wanted), resolve);
}

void EditBinder::build (rust::Box<EngineSong> wanted, const AssetResolver& resolve)
{
    const auto plan = engine_plan (*engine_song_blank(), *wanted);
    carryOut (std::move (wanted), plan, resolve, false);
}

/** Take everything we made away, keeping installed plugins' state. */
void EditBinder::clearAll()
{
    kept.clear();
    for (size_t i = 0; i < rows.size(); ++i)
        stashRow (i);
    stashInserts (master, "master", song->settings().master_inserts);

    // Tracktion's global tracks (tempo, markers, chords, arranger, master) stay.
    for (auto t : te::getTopLevelTracks (edit))
        if (dynamic_cast<te::AudioTrack*> (t) != nullptr || dynamic_cast<te::FolderTrack*> (t) != nullptr)
            edit.deleteTrack (t);
    rows.clear();
    for (auto& p : pluginsOf (master))
        if (p != nullptr)
            p->deleteFromParent();
    master = {};

    edit.clickTrackEmphasiseBars = true;
    // Tracktion's master volume comes after the whole plugin list, which
    // would put the fader after the meter, so it stays at 0 dB and the fader
    // is a volume plugin of ours.
    if (auto vol = edit.getMasterVolumePlugin())
        vol->setVolumeDb (0.0f);
}

void EditBinder::carryOut (rust::Box<EngineSong> next, const BridgePlan& plan, const AssetResolver& resolve, bool recording)
{
    stashFor = toJuce (song->alternate());
    if (plan.full || song->is_blank())
        clearAll();

    bool routesChanged = false, valuesOnly = ! plan.steps.empty(), settle = std::exchange (lowLatencyChanged, false) || (settleWaits && ! recording);
    for (const auto& s : plan.steps)
        if (s.what == StepKind::Remove && (size_t) s.row < rows.size())
            removeRow ((size_t) s.row);

    // The rows that go on, in their new places.
    auto was = std::move (rows);
    rows.clear();
    rows.resize (plan.from.size());
    std::vector<int> before (plan.from.size(), -1);
    for (size_t i = 0; i < rows.size(); ++i)
    {
        const auto o = plan.from[i];
        if (o >= 0 && (size_t) o < was.size())
        {
            rows[i] = std::move (was[(size_t) o]);
            before[i] = o;
        }
        else
            rows[i].id = toJuce (next->node (i).id); // one that goes on has its own
    }
    was.clear();
    const auto last = std::exchange (song, std::move (next)); // the steps read the new song
    preview->hands->follow (*song);

    for (const auto& s : plan.steps)
    {
        const auto i = (size_t) juce::jmax (0, (int) s.row);
        const bool onMaster = s.row < 0;
        if (! onMaster && s.what != StepKind::Remove && i >= rows.size())
            continue; // never: a row the song doesn't have
        switch (s.what)
        {
            case StepKind::Remove:     valuesOnly = false; routesChanged = true; break;
            case StepKind::Add:        addTrack (i, s.other, s.after); valuesOnly = false; routesChanged = true; break;
            case StepKind::Move:       putTrack (i, s.other, s.after); valuesOnly = false; routesChanged = true; break;
            case StepKind::Name:       rows[i].track->setName (toJuce (song->node (i).name)); break;
            case StepKind::Fader:      onMaster ? setMasterFader() : setFader (i); break;
            case StepKind::Switches:   setSwitches (i); break;
            case StepKind::Chain:
                valuesOnly = false;
                if (onMaster)
                    arrangeMaster (s, *last);
                else
                {
                    std::optional<BridgeNode> had;
                    if (before[i] >= 0)
                        had = last->node ((size_t) before[i]);
                    arrangeTrack (i, s, had ? &*had : nullptr);
                    // Its first plugin (a send) makes a plain folder one that has an output.
                    routesChanged = routesChanged || isPlainFolder (song->kind (i));
                }
                break;
            case StepKind::Insert:
            {
                const auto slot = (size_t) juce::jmax (0, (int) s.slot);
                auto& r = onMaster ? master : rows[i];
                const auto list = onMaster ? song->settings().master_inserts : song->node (i).inserts;
                if (slot < r.inserts.size() && slot < list.size())
                    setInsert (r.inserts[slot], list[slot], s.row, (int) slot, s.lanes);
                break;
            }
            case StepKind::Instrument: setInstrument (i, s.lanes); break;
            case StepKind::Send:       setSend (i, (size_t) juce::jmax (0, (int) s.slot)); break;
            case StepKind::Output:     valuesOnly = false; routesChanged = true; break;
            case StepKind::Key:        setKey (i, (size_t) juce::jmax (0, (int) s.slot), s.other); valuesOnly = false; break;
            case StepKind::Clips:      changeClips (i, s.clips, resolve); break;
            case StepKind::Tempo:      song->hush_hands(); setTempo(); break;
            case StepKind::Click:
                edit.clickTrackEnabled = song->settings().click != 0;
                edit.clickTrackRecordingOnly = song->settings().click == 1;
                break;
            case StepKind::ClickLevel: setClickLevel (song->settings().click_level_db); break;
            case StepKind::CountIn:
            {
                const auto bars = song->settings().count_in_bars;
                edit.setCountInMode (bars == 0 ? te::Edit::CountIn::none
                                   : bars == 1 ? te::Edit::CountIn::oneBar
                                               : te::Edit::CountIn::twoBar);
                break;
            }
            case StepKind::Cycle:
                cycle.set (song->settings().cycle_from, song->settings().cycle_to, (double) song->sample_rate());
                break;
            case StepKind::PluginsOn:  settle = true; break;
        }
    }
    if (routesChanged)
        settleOutputs();
    // A finished take leaves a clip of Tracktion's own, whatever the edit was.
    if ((! valuesOnly || foreignClips()) && ! recording)
    {
        settle = tryMissingPlugins() || settle;
        tidyClips (resolve);
    }
    if (settle)
        settleWaits = ! settlePlugins (recording);
}

/** The song's tempo and meter changes, all of them, as Tracktion's own. The
    list is put in whole: Tracktion works the new times out first and holds
    the audio only to move them in, and what plays goes on from the same
    beat. Ramps are already steps (bl-model tempo.rs), so both sides add up
    the same numbers; Tracktion's own ramps are never used. */
void EditBinder::setTempo()
{
    juce::ValueTree list (te::IDs::TEMPOSEQUENCE);
    for (const auto& t : song->tempo_steps())
        list.appendChild (te::TempoSetting::create (te::BeatPosition::fromBeats (t.beat), t.bpm, t.hold ? 0.0f : 1.0f), nullptr);
    for (const auto& m : song->meter_steps())
        list.appendChild (te::createValueTree (te::IDs::TIMESIG,
                                               te::IDs::numerator, (int) m.beats,
                                               te::IDs::denominator, (int) m.unit,
                                               te::IDs::startBeat, m.beat), nullptr);
    auto old = edit.state.getChildWithName (te::IDs::TEMPOSEQUENCE);
    const auto at = edit.state.indexOf (old);
    edit.state.addChild (list, at, nullptr);
    edit.tempoSequence.setState (list, false);
    if (at >= 0)
        edit.state.removeChild (old, nullptr);
    preview->clock->follow (*song);
    edit.invalidateStoredLength();
    edit.restartPlayback(); // Tracktion only notices changes inside the list
}

//==============================================================================
// Tracks

void EditBinder::removeRow (size_t row)
{
    // A folder takes everything in it along: keep all their plugins' states.
    auto* gone = rows[row].track.get();
    if (gone == nullptr)
        return;
    for (size_t i = 0; i < rows.size(); ++i)
        if (rows[i].track != nullptr && (rows[i].track.get() == gone || rows[i].track->isAChildOf (*gone)))
            stashRow (i);
    edit.deleteTrack (gone);
}

void EditBinder::addTrack (size_t row, int parentRow, int afterRow)
{
    const auto n = song->node (row);
    auto* parent = parentRow >= 0 ? trackForNode ((size_t) parentRow) : nullptr;
    te::TrackInsertPoint ip (parent, siblingBefore (parent, afterRow));
    te::Track::Ptr track;
    if (n.kind == "summing_stack")
        track = edit.insertNewFolderTrack (ip, nullptr, true);
    else if (isPlainFolder (n.kind))
        track = edit.insertNewFolderTrack (ip, nullptr, false);
    else
        track = edit.insertNewAudioTrack (ip, nullptr, true);
    jassert (track != nullptr);
    rows[row].track = track;
    putTrack (row, parentRow, afterRow);
    track->setName (toJuce (n.name));
    // Our fader in the place of Tracktion's. First ours, then the other
    // away: a stack is one only while it has a plugin.
    if (auto* list = pluginListFor (*track); list != nullptr && ! isPlainFolder (n.kind))
    {
        rows[row].fader = makeFader();
        list->insertPlugin (rows[row].fader, 0, nullptr);
        for (int k = list->size(); --k >= 0;)
            if (dynamic_cast<te::VolumeAndPanPlugin*> ((*list)[k]) != nullptr)
                (*list)[k]->deleteFromParent();
    }
    setFader (row);
    setSwitches (row);
}

te::Track* EditBinder::siblingBefore (te::Track* parent, int afterRow) const
{
    if (afterRow >= 0)
        return trackForNode ((size_t) afterRow);
    if (parent != nullptr)
        return nullptr;
    // The first of ours comes after Tracktion's global tracks.
    te::Track* global = nullptr;
    for (auto* t : te::getTopLevelTracks (edit))
        if (dynamic_cast<te::AudioTrack*> (t) == nullptr && dynamic_cast<te::FolderTrack*> (t) == nullptr)
            global = t;
    return global;
}

void EditBinder::putTrack (size_t row, int parentRow, int afterRow)
{
    auto* parent = parentRow >= 0 ? trackForNode ((size_t) parentRow) : nullptr;
    auto* before = siblingBefore (parent, afterRow);
    auto& state = rows[row].track->state;
    auto list = state.getParent();
    const int from = list.indexOf (state);
    int to = before != nullptr ? list.indexOf (before->state) + 1 : 0;
    if (from < to)
        --to;
    if (from == to || from < 0)
        return;
    list.moveChild (from, to, nullptr);
    edit.restartPlayback(); // Tracktion doesn't notice a new order by itself
}

void EditBinder::setFader (size_t row)
{
    if (auto* g = dynamic_cast<GainPlugin*> (rows[row].fader.get()))
        g->getGains().follow_strip (*song, (int32_t) row);
}

void EditBinder::setSwitches (size_t row)
{
    const auto n = song->node (row);
    // A solo is silence on all the others, by the song's own rule: Tracktion
    // has another, that knows no stacks that play into a bus.
    const bool silent = n.mute || ! n.active || n.silenced;
    if (auto at = dynamic_cast<te::AudioTrack*> (rows[row].track.get()))  at->setMute (silent);
    if (auto ft = dynamic_cast<te::FolderTrack*> (rows[row].track.get())) ft->setMute (silent);
}

void EditBinder::setOutput (size_t row, int toRow)
{
    auto* out = rows[row].track != nullptr ? te::getTrackOutput (*rows[row].track) : nullptr;
    if (out == nullptr)
        return;
    out->setOutputToDefaultDevice (false);
    if (auto* bus = toRow >= 0 ? dynamic_cast<te::AudioTrack*> (trackForNode ((size_t) toRow)) : nullptr)
        out->setOutputToTrack (bus);
}

/** Every route at once. Tracktion keeps a stack's output on the first audio
    track inside it, and writes an output down as the bus's number, so
    adding, moving or removing any track can lose or change the others'. */
void EditBinder::settleOutputs()
{
    std::map<te::TrackOutput*, te::AudioTrack*> want;
    for (size_t i = 0; i < rows.size(); ++i)
        if (const int to = song->output_row (i); to >= 0 && rows[i].track != nullptr)
            if (auto* out = te::getTrackOutput (*rows[i].track))
                want[out] = dynamic_cast<te::AudioTrack*> (trackForNode ((size_t) to));
    for (auto& r : rows)
    {
        auto* at = dynamic_cast<te::AudioTrack*> (r.track.get());
        if (at == nullptr)
            continue;
        auto& out = at->getOutput();
        const auto it = want.find (&out);
        auto* bus = it != want.end() ? it->second : nullptr;
        if (out.getDestinationTrack() != bus)
        {
            out.setOutputToDefaultDevice (false);
            if (bus != nullptr)
                out.setOutputToTrack (bus);
        }
        else if (bus != nullptr)
            out.flushStateToValueTree(); // its number may have changed
    }
}

/** A compressor or gate keyed from another track: Tracktion sends that
    track's sound on a bus of its own into the plugin's inputs 3 and 4. */
void EditBinder::setKey (size_t row, size_t slot, int fromRow)
{
    auto* d = dynamic_cast<DspPlugin*> (insertPlugin (row, slot));
    if (d == nullptr || ! d->isKeyable())
        return;
    if (auto* source = fromRow >= 0 ? trackForNode ((size_t) fromRow) : nullptr)
    {
        d->setSidechainSourceID (source->itemID);
        if (d->getNumWires() == 0)
            d->guessSidechainRouting();
        return;
    }
    d->setSidechainSourceID ({});
    d->state.removeChild (d->state.getChildWithName (te::IDs::SIDECHAINCONNECTIONS), nullptr);
}

//==============================================================================
// Plugins

/** Put `want` in the list in that order, taking `had` away where it isn't
    wanted any more. What's already in place isn't touched. */
static void arrange (te::PluginList& list, const std::vector<te::Plugin::Ptr>& had, std::vector<te::Plugin::Ptr> want)
{
    want.erase (std::remove (want.begin(), want.end(), nullptr), want.end());
    for (const auto& p : had)
        if (p != nullptr && std::find (want.begin(), want.end(), p) == want.end())
            p->deleteFromParent();
    for (int i = 0; i < (int) want.size(); ++i)
        if (list[i] != want[(size_t) i].get())
            list.insertPlugin (want[(size_t) i], i, nullptr);
}

std::vector<te::Plugin::Ptr> EditBinder::pluginsOf (const Row& r)
{
    std::vector<te::Plugin::Ptr> all { r.seam, r.returns, r.midiFx, r.instrument.plugin, r.mono, r.guard, r.meter, r.fader, r.preview };
    for (const auto& s : r.inserts)
        all.insert (all.end(), { s.tap, s.plugin, s.trim });
    for (const auto& s : r.rides)
        all.insert (all.end(), { s.on, s.off });
    all.insert (all.end(), r.sends.begin(), r.sends.end());
    return all;
}

/** The inserts as the song has them, going on with the old ones `keep`
    names; the rest are made. */
void EditBinder::makeInserts (Row& r, const rust::Vec<BridgeInsert>& want, const rust::Vec<int32_t>& keep,
                              const rust::Vec<BridgeInsert>* had, const juce::String& nodeId, int row)
{
    auto old = std::move (r.inserts);
    r.inserts.clear();
    r.inserts.resize (keep.size());
    for (size_t s = 0; s < keep.size() && s < want.size(); ++s)
    {
        if (keep[s] >= 0 && (size_t) keep[s] < old.size())
            r.inserts[s] = std::exchange (old[(size_t) keep[s]], {});
    }
    // What isn't kept: its state may be wanted again (undo).
    if (had != nullptr)
        for (size_t s = 0; s < old.size() && s < had->size(); ++s)
            stash (old[s], (*had)[s], nodeId + "/" + slotKey (*had, s));
    for (size_t s = 0; s < keep.size() && s < want.size(); ++s)
    {
        auto& slot = r.inserts[s];
        const auto& ins = want[s];
        const bool playing = slot.plugin != nullptr;
        if (! playing)
        {
            slot.plugin = makeInsert (edit, ins, *preview->clock);
            if (isKept (ins))
                unstash (slot, ins, nodeId + "/" + slotKey (want, s));
            followLanes (slot.plugin.get(), row, (int) s);
        }
        // Backline's own plugins blend and gain-match inside; any other gets
        // a tap before it and a trim after it.
        if (slot.plugin == nullptr || ! song->wraps (row, s))
        {
            slot.tap = slot.trim = nullptr;
            slot.shared = nullptr;
        }
        else if (slot.shared == nullptr)
        {
            slot.shared = std::make_shared<MatchShared> (*slot.plugin, playing);
            slot.shared->set (ins);
            slot.shared->getLanes().follow_blend (*song, row, (uint32_t) s);
            auto make = [&] (MatchPlugin::Role role)
            {
                auto m = newPlugin<MatchPlugin> (edit);
                if (auto* mp = dynamic_cast<MatchPlugin*> (m.get()))
                    mp->setup (role, slot.shared);
                return m;
            };
            slot.tap = make (MatchPlugin::Role::tap);
            slot.trim = make (MatchPlugin::Role::trim);
        }
    }
}

static void addInserts (std::vector<te::Plugin::Ptr>& want, const std::vector<te::Plugin::Ptr>& slots)
{
    want.insert (want.end(), slots.begin(), slots.end());
}

void EditBinder::arrangeTrack (size_t row, const BridgeStep& step, const BridgeNode* had)
{
    const auto n = song->node (row);
    auto& r = rows[row];
    auto* list = r.track != nullptr ? pluginListFor (*r.track) : nullptr;
    if (list == nullptr)
        return;
    auto old = pluginsOf (r);
    const bool on = n.active && r.fader != nullptr;
    auto keepIf = [this] (te::Plugin::Ptr& p, bool wanted, auto&& make)
    {
        if (! wanted)
            p = nullptr;
        else if (p == nullptr)
            p = make();
    };

    // Recordings can jump while they play; the inserts shouldn't hear it.
    keepIf (r.seam, on && n.kind == "audio_track", [&] { return newPlugin<SeamPlugin> (edit); });

    // The aux return of a bus something sends to.
    const int bus = song->return_bus (row);
    keepIf (r.returns, bus >= 0, [&] { return newPlugin<te::AuxReturnPlugin> (edit); });
    if (r.returns != nullptr && (int) r.returns->state.getProperty (te::IDs::busNum, -1) != bus)
        r.returns->state.setProperty (te::IDs::busNum, bus, nullptr);

    // The instrument, so the track's MIDI reaches it and its sound runs
    // through the inserts; before an installed one, the MIDI FX.
    if (! step.keep_instrument)
    {
        if (had != nullptr && ! had->instrument.empty())
            stash (r.instrument, had->instrument[0], r.id + "/inst");
        r.instrument = {};
    }
    const bool plays = on && n.kind == "instrument_track" && ! n.instrument.empty();
    if (! plays)
        r.instrument = {};
    else if (r.instrument.plugin == nullptr)
    {
        r.instrument.plugin = makeInstrument (edit, n, *preview->clock);
        if (isKept (n.instrument[0]))
            unstash (r.instrument, n.instrument[0], r.id + "/inst");
        followLanes (r.instrument.plugin.get(), (int) row, -1);
    }
    if (! step.keep_midi_fx)
        r.midiFx = nullptr;
    keepIf (r.midiFx, r.instrument.plugin != nullptr && n.instrument[0].host == 2, [&]
    {
        auto p = makeMidiFx (edit, n, *preview->clock);
        followLanes (p.get(), (int) row, -1);
        return p;
    });

    makeInserts (r, n.inserts, step.keep, had != nullptr ? &had->inserts : nullptr, r.id, (int) row);
    // Mono after the inserts, so the pan knob places the mono sound.
    keepIf (r.mono, on && n.mono, [&] { return newPlugin<MonoPlugin> (edit); });

    auto oldSends = std::move (r.sends);
    auto oldRides = std::move (r.rides);
    r.sends.assign (step.keep_sends.size(), nullptr);
    r.rides.assign (step.keep_sends.size(), {});
    for (size_t s = 0; s < r.sends.size() && s < n.sends.size(); ++s)
    {
        if (const auto k = step.keep_sends[s]; k >= 0 && (size_t) k < oldSends.size())
        {
            r.sends[s] = oldSends[(size_t) k];
            r.rides[s] = oldRides[(size_t) k];
        }
        else if (song->send_busses (row)[s] >= 0)
            r.sends[s] = newPlugin<te::AuxSendPlugin> (edit);
        auto& ride = r.rides[s];
        const bool rides = r.sends[s] != nullptr && song->rides (row, s), had = ride.on != nullptr;
        if (rides && ! had)
        {
            auto dry = std::make_shared<GainPlugin::Dry>();
            auto make = [&] (GainPlugin::Role role)
            {
                auto p = newPlugin<GainPlugin> (edit);
                if (auto* g = dynamic_cast<GainPlugin*> (p.get()))
                    g->setRide (role, dry);
                return p;
            };
            ride = { make (GainPlugin::Role::rideOn), make (GainPlugin::Role::rideOff) };
        }
        else if (! rides)
            ride = {};
        if (step.keep_sends[s] < 0 || rides != had)
            setSend (row, s);
    }

    // A plain folder carries no audio of its own, and Tracktion would treat
    // a folder with any plugin as a summing one: no meter there.
    keepIf (r.meter, n.active && ! isPlainFolder (n.kind), [&]
    {
        r.tap = std::make_shared<MeterTap> (1);
        auto p = newPlugin<MeterPlugin> (edit);
        if (auto* m = dynamic_cast<MeterPlugin*> (p.get()))
            m->setTap (r.tap, 0, false);
        return p;
    });
    if (r.meter == nullptr)
        r.tap = nullptr;

    std::vector<te::Plugin::Ptr> want { r.seam, r.returns, r.midiFx, r.instrument.plugin };
    for (const auto& s : r.inserts)
        addInserts (want, { s.tap, s.plugin, s.trim });
    want.push_back (r.mono);
    bool early = false;
    for (size_t s = 0; s < r.sends.size(); ++s)
        early = early || (n.sends[s].pre && r.sends[s] != nullptr);
    keepIf (r.guard, early, [&]
    {
        auto p = newPlugin<GuardPlugin> (edit);
        if (auto* g = dynamic_cast<GuardPlugin*> (p.get()))
            g->setGuard (ears->strip());
        return p;
    });
    want.push_back (r.guard);
    for (size_t s = 0; s < r.sends.size(); ++s)
        if (n.sends[s].pre)
            addInserts (want, { r.rides[s].on, r.sends[s], r.rides[s].off });
    if (n.meter_pre)
        want.push_back (r.meter);
    want.push_back (r.fader);
    for (size_t s = r.sends.size(); s-- > 0;)
        if (! n.sends[s].pre)
            addInserts (want, { r.rides[s].on, r.sends[s], r.rides[s].off });
    // Whatever Tracktion put there itself (its level meter).
    for (auto* p : *list)
        if (std::find (old.begin(), old.end(), p) == old.end())
            want.push_back (p);
    if (! n.meter_pre)
        want.push_back (r.meter);
    arrange (*list, old, std::move (want));
}

/** The master's own chain, in order: its inserts, the master fader, the
    mono check, the meter, then the browser's preview: heard, never measured. */
void EditBinder::arrangeMaster (const BridgeStep& step, const EngineSong& had)
{
    const auto& s = song->settings();
    auto old = pluginsOf (master);
    makeInserts (master, s.master_inserts, step.keep, &had.settings().master_inserts, "master", -1);
    if (master.fader == nullptr)
        master.fader = makeFader();
    if (! s.master_mono)
        master.mono = nullptr;
    else if (master.mono == nullptr)
        master.mono = newPlugin<MonoPlugin> (edit);
    if (master.meter == nullptr)
    {
        master.tap = std::make_shared<MeterTap> (1);
        master.meter = newPlugin<MeterPlugin> (edit);
        if (auto* m = dynamic_cast<MeterPlugin*> (master.meter.get()))
            m->setTap (master.tap, 0, true); // the master always shows true peak
    }
    if (master.preview == nullptr)
    {
        master.preview = newPlugin<PreviewPlugin> (edit);
        if (auto* p = dynamic_cast<PreviewPlugin*> (master.preview.get()))
            p->setDeck (preview);
    }
    std::vector<te::Plugin::Ptr> want;
    for (const auto& slot : master.inserts)
        addInserts (want, { slot.tap, slot.plugin, slot.trim });
    addInserts (want, { master.fader, master.mono, master.meter, master.preview });
    arrange (edit.getMasterPluginList(), old, std::move (want));
}

te::Plugin::Ptr EditBinder::makeFader()
{
    auto p = newPlugin<GainPlugin> (edit);
    if (auto* g = dynamic_cast<GainPlugin*> (p.get()))
        g->setGuard (ears->strip());
    return p;
}

bool EditBinder::isShut (int index, te::EditItemID sick) const
{
    if (index >= (int) rows.size())
        return false;
    const auto& r = index < 0 ? master : rows[(size_t) index];
    if (sick.isValid())
    {
        const auto* list = index < 0 ? &edit.getMasterPluginList() : r.track != nullptr ? pluginListFor (*r.track) : nullptr;
        for (int i = list != nullptr ? list->size() : 0; --i >= 0;)
            if ((*list)[i]->itemID == sick)
                return true;
    }
    const auto* early = dynamic_cast<GuardPlugin*> (r.guard.get());
    const auto* fader = dynamic_cast<GainPlugin*> (r.fader.get());
    return (early != nullptr && early->isShut()) || (fader != nullptr && fader->isShut());
}

void EditBinder::setMasterFader()
{
    if (auto* g = dynamic_cast<GainPlugin*> (master.fader.get()))
        g->getGains().follow_strip (*song, -1);
}

void EditBinder::followLanes (te::Plugin* p, int row, int slot)
{
    if (p == nullptr)
        return;
    if (auto* d = dynamic_cast<DspPlugin*> (p))
        d->getLanes().follow_insert (*song, row, (uint32_t) juce::jmax (0, slot));
    else if (auto* i = dynamic_cast<InstrumentPlugin*> (p))
        i->getLanes().follow_instrument (*song, row);
    else
        followLines (*p, song->lines (row, slot));
}

/** New values on a plugin that goes on playing. */
void EditBinder::setInsert (Slot& slot, const BridgeInsert& ins, int row, int at, bool lanes)
{
    if (slot.plugin == nullptr)
        return;
    if (lanes)
        followLanes (slot.plugin.get(), row, at);
    if (lanes && slot.shared != nullptr)
        slot.shared->getLanes().follow_blend (*song, row, (uint32_t) at);
    if (auto* d = dynamic_cast<DspPlugin*> (slot.plugin.get()))
    {
        for (size_t k = 0; k < ins.values.size(); ++k)
            if (d->getValue (k) != ins.values[k])
                d->setValue (k, ins.values[k]);
        d->setMix (ins.mix);
        d->setMatching (ins.gain_match, ins.delta);
        return;
    }
    if (ins.host == 1 && ! isKept (ins)) // a kept one's settings are its state, as an installed plugin's
    {
        const auto delay = slot.plugin->getLatencySeconds();
        setEngineValues (*slot.plugin, ins);
        if (slot.plugin->getLatencySeconds() != delay)
            edit.restartPlayback(); // everything else lines up with it again
    }
    if (slot.shared != nullptr)
        slot.shared->set (ins);
    if (isKept (ins))
        loadState (slot, toJuce (ins.state));
}

void EditBinder::setInstrument (size_t row, bool lanes)
{
    const auto n = song->node (row);
    auto& r = rows[row];
    if (n.instrument.empty())
        return;
    const auto& ins = n.instrument[0];
    if (lanes)
        for (auto* p : { r.instrument.plugin.get(), r.midiFx.get() })
            followLanes (p, (int) row, -1);
    auto* own = dynamic_cast<InstrumentPlugin*> (r.instrument.plugin.get());
    if (own != nullptr)
        for (size_t k = 0; k < ins.values.size(); ++k)
            own->setValue (k, ins.values[k]);
    else if (isKept (ins))
        loadState (r.instrument, toJuce (ins.state));
    if (auto* p = own != nullptr ? own : dynamic_cast<InstrumentPlugin*> (r.midiFx.get()))
    {
        const auto fx = midiFxOf (n);
        for (size_t f = 0; f < fx.size(); ++f)
            for (size_t k = 0; k < fx[f].values.size(); ++k)
                p->setFxValue (f, k, fx[f].values[k]);
    }
}

void EditBinder::setSend (size_t row, size_t slot)
{
    const auto n = song->node (row);
    auto* send = slot < rows[row].sends.size() ? dynamic_cast<te::AuxSendPlugin*> (rows[row].sends[slot].get()) : nullptr;
    if (send == nullptr || slot >= n.sends.size())
        return;
    const int bus = song->send_busses (row)[slot];
    if ((int) send->state.getProperty (te::IDs::busNum, -1) != bus)
        send->state.setProperty (te::IDs::busNum, bus, nullptr);
    auto* ride = dynamic_cast<GainPlugin*> (rows[row].rides[slot].on.get());
    if (ride != nullptr)
        ride->getGains().follow_send (*song, (uint32_t) row, (uint32_t) slot);
    // Off, it passes nothing, whoever has the say in its level.
    const auto level = n.sends[slot].on ? (float) n.sends[slot].level_db : -100.0f;
    send->setGainDb (ride != nullptr ? 0.0f : level);
}

int EditBinder::getNumMissingPlugins() const
{
    int n = 0;
    const auto look = [&n] (const Slot& s, const BridgeInsert& i)
    {
        auto* shell = dynamic_cast<te::ExternalPlugin*> (s.plugin.get());
        if (i.host == 2 && ! i.bypass && (s.plugin == nullptr || (shell != nullptr && shell->isMissing())))
            ++n;
    };
    const auto all = [&look] (const std::vector<Slot>& slots, const rust::Vec<BridgeInsert>& inserts)
    {
        for (size_t s = 0; s < slots.size() && s < inserts.size(); ++s)
            look (slots[s], inserts[s]);
    };
    for (size_t i = 0; i < rows.size() && i < song->nodes().size(); ++i)
    {
        const auto& node = song->nodes()[i];
        if (! node.active)
            continue;
        all (rows[i].inserts, node.inserts);
        if (! node.instrument.empty())
            look (rows[i].instrument, node.instrument[0]);
    }
    all (master.inserts, song->settings().master_inserts);
    return n;
}

/** Installed plugins a scan has found since their track was built, and those
    that were on the list but couldn't be loaded: Tracktion leaves a shell
    for one, which passes the sound and never tries again by itself. */
bool EditBinder::tryMissingPlugins()
{
    const int types = edit.engine.getPluginManager().knownPluginList.getNumTypes();
    if (std::exchange (typesSeen, types) == types)
        return false;
    auto missing = [this] (Slot& s, const BridgeInsert& i, const juce::String& key)
    {
        if (i.host != 2)
            return false;
        auto* shell = dynamic_cast<te::ExternalPlugin*> (s.plugin.get());
        const bool off = shell != nullptr && PluginWatch::isOff (shell->desc);
        if (off && ! shell->isMissing())
            stash (s, i, key); // for when it's given back
        if (shell != nullptr && (off || shell->isMissing()))
        {
            shell->hideWindowForShutdown();
            shell->removeFromParent();
            s.plugin = nullptr; // what it kept is in the song
        }
        return s.plugin == nullptr;
    };
    auto stay = [] (BridgeStep& s, size_t inserts, size_t sends)
    {
        for (size_t k = 0; k < inserts; ++k) s.keep.push_back ((int32_t) k);
        for (size_t k = 0; k < sends; ++k)   s.keep_sends.push_back ((int32_t) k);
        s.keep_instrument = s.keep_midi_fx = true;
    };
    bool any = false;
    for (size_t i = 0; i < rows.size(); ++i)
    {
        const auto& n = song->nodes()[i];
        bool here = n.active && ! n.instrument.empty() && missing (rows[i].instrument, n.instrument[0], rows[i].id + "/inst");
        for (size_t s = 0; s < rows[i].inserts.size(); ++s)
            here = missing (rows[i].inserts[s], n.inserts[s], rows[i].id + "/" + slotKey (n.inserts, s)) || here;
        if (! here)
            continue;
        BridgeStep step {};
        stay (step, rows[i].inserts.size(), rows[i].sends.size());
        arrangeTrack (i, step, &n);
        any = true;
    }
    const auto& mi = song->settings().master_inserts;
    bool here = false;
    for (size_t s = 0; s < master.inserts.size() && s < mi.size(); ++s)
        here = missing (master.inserts[s], mi[s], "master/" + slotKey (mi, s)) || here;
    if (here)
    {
        BridgeStep step {};
        stay (step, master.inserts.size(), 0);
        arrangeMaster (step, *song);
    }
    return any || here;
}

//==============================================================================
// The click

void EditBinder::setClickLevel (double db)
{
    // Tracktion plays the click between -14 and 0 dB; the rest of the level
    // (down to -60, up to +6) goes into its own sounds, written quieter or
    // louder (M1 gap).
    const auto level = juce::jlimit (-60.0f, 6.0f, std::isfinite (db) ? (float) db : 0.0f);
    const auto volume = juce::jlimit (juce::Decibels::gainToDecibels (0.2f), 0.0f, level); // its own floor
    setClickSounds (edit.engine, level - volume);
    edit.setClickTrackVolume (juce::Decibels::decibelsToGain (volume));
}

//==============================================================================
// Clips: positions are in project samples.

void EditBinder::changeClips (size_t row, const rust::Vec<BridgeClipChange>& changes, const AssetResolver& resolve)
{
    auto& r = rows[row];
    auto had = std::move (r.clips);
    r.clips.clear();
    r.clips.resize (changes.size());
    const auto clips = song->clips (row);
    // Tracktion goes straight from the old sound to the new, which clicks.
    if (auto* seam = dynamic_cast<SeamPlugin*> (r.seam.get()))
    {
        const auto at = song->playhead();
        bool midway = false;
        for (size_t k = 0; k < changes.size() && k < clips.size(); ++k)
            midway |= ! changes[k].same && clips[k].start < at && at < clips[k].start + clips[k].length;
        seam->expectJump (midway);
    }
    for (size_t k = 0; k < changes.size(); ++k)
        if (const auto o = changes[k].from; o >= 0 && (size_t) o < had.size())
            r.clips[k] = std::exchange (had[(size_t) o], {});
    for (auto& gone : had)
        if (gone.clip != nullptr)
            gone.clip->removeFromParent();
    for (size_t k = 0; k < changes.size() && k < clips.size(); ++k)
    {
        auto& p = r.clips[k];
        const auto& ch = changes[k];
        if (p.clip == nullptr)
            placeClip (row, k, clips[k], resolve);
        else if (! ch.same)
        {
            // The same clip goes on in another file.
            if (auto* wave = dynamic_cast<te::WaveAudioClip*> (p.clip.get()); wave != nullptr && ch.file)
            {
                const auto file = fileOf (clips[k], resolve);
                if (! file.existsAsFile())
                {
                    std::exchange (p, {}).clip->removeFromParent();
                    continue;
                }
                openIfSoon (clips[k], file);
                wave->getSourceFileReference().setToDirectFileReference (file, false);
            }
            if (auto* wave = dynamic_cast<te::WaveAudioClip*> (p.clip.get()))
                setWaveClip (*wave, p, clips[k], ch.placed, ch.line);
            else if (auto* midi = dynamic_cast<te::MidiClip*> (p.clip.get()))
                setMidiClip (*midi, p, clips[k], ch);
        }
    }
}

void EditBinder::placeClip (size_t row, size_t k, const BridgeClip& c, const AssetResolver& resolve)
{
    auto* at = dynamic_cast<te::AudioTrack*> (rows[row].track.get());
    if (at == nullptr || ! resolve)
        return;
    auto& p = rows[row].clips[k];
    const double rate = juce::jmax (1.0, (double) song->sample_rate());
    if (song->kind (row) == "instrument_track")
    {
        const te::TimeRange range { te::TimePosition::fromSeconds ((double) c.start / rate),
                                    te::TimeDuration::fromSeconds ((double) c.length / rate) };
        if (auto clip = at->insertMIDIClip (range, nullptr))
        {
            p.clip = clip;
            BridgeClipChange all {};
            all.placed = true;
            all.notes_in = (uint32_t) c.notes.size();
            setMidiClip (*clip, p, c, all);
        }
        return;
    }
    const auto file = fileOf (c, resolve);
    if (! file.existsAsFile())
        return;
    openIfSoon (c, file);
    if (auto clip = insertWave (*at, c, file))
    {
        p.clip = clip;
        setWaveClip (*clip, p, c, true, true);
    }
}

/** Tracktion fills in a new clip one property at a time, and everything
    listening hears of each: half the time of a cut through 1,000 tracks. So
    only the first clip of a file is made that way; the others begin as a copy
    of what that one was then. */
te::WaveAudioClip::Ptr EditBinder::insertWave (te::AudioTrack& track, const BridgeClip& c, const juce::File& file)
{
    const auto position = positionOf (c, juce::jmax (1.0, (double) song->sample_rate()));
    // By its recording's name, whichever copy of it plays now.
    const auto name = toJuce (c.asset).upToFirstOccurrenceOf ("@", false, false);
    auto& first = newClips[file.getFullPathName()];
    if (! first.isValid())
    {
        auto clip = track.insertWaveClip (name, file, position, false);
        if (clip != nullptr)
        {
            first = clip->state.createCopy();
            // Any but Tracktion's own, which it would mix a new one for.
            first.setProperty (te::IDs::colour, juce::Colours::grey.toString(), nullptr);
        }
        return clip;
    }
    auto state = first.createCopy();
    state.setProperty (te::IDs::name, name, nullptr);
    state.setProperty (te::IDs::start, position.getStart().inSeconds(), nullptr);
    state.setProperty (te::IDs::length, position.getLength().inSeconds(), nullptr);
    state.setProperty (te::IDs::offset, position.getOffset().inSeconds(), nullptr);
    edit.createNewItemID().writeID (state, nullptr);
    return dynamic_cast<te::WaveAudioClip*> (te::insertClipWithState (track, state));
}

juce::File EditBinder::fileOf (const BridgeClip& c, const AssetResolver& resolve)
{
    const auto id = toJuce (c.asset);
    if (const auto it = files.find (id); it != files.end())
        return it->second;
    if (! resolve)
        return {};
    const auto file = resolve (id);
    // One that isn't there may be made yet.
    if (file.existsAsFile())
        files[id] = file;
    return file;
}

void EditBinder::openIfSoon (const BridgeClip& c, const juce::File& file) const
{
    auto* ctx = edit.getCurrentPlaybackContext();
    if (ctx == nullptr || ! ctx->isPlaying())
        return;
    const double rate = juce::jmax (1.0, (double) song->sample_rate());
    const auto known = song->playhead();
    const auto at = known >= 0 ? known : (int64_t) (ctx->getPosition().inSeconds() * rate);
    if (c.start > at + (int64_t) (rate / 2.0) || c.start + c.length <= at)
        return;
    const auto reader = edit.engine.getAudioFileManager().cache.createReader (te::AudioFile (edit.engine, file));
    if (reader == nullptr)
        return;
    // Read for real: the file is mapped here, and where it's needed first is
    // in memory by the time the audio thread asks.
    auto from = c.offset + juce::jmax<int64_t> (0, at - c.start);
    if (c.loop_length > 0)
        from = c.loop_start + from % c.loop_length;
    constexpr int frames = 8192;
    juce::AudioBuffer<float> first (juce::jlimit (1, 2, reader->getNumChannels()), frames);
    const auto channels = juce::AudioChannelSet::canonicalChannelSet (first.getNumChannels());
    reader->setReadPosition (from);
    // -1: map it now, on this thread (a debug build grumbles about it).
    reader->readSamples (frames, first, channels, 0, channels, -1);
}

te::ClipPosition EditBinder::positionOf (const BridgeClip& c, double rate)
{
    return { { te::TimePosition::fromSeconds ((double) c.start / rate),
               te::TimeDuration::fromSeconds ((double) c.length / rate) },
             te::TimeDuration::fromSeconds ((double) std::max<int64_t> (0, c.offset) / rate) };
}

void EditBinder::setWaveClip (te::WaveAudioClip& clip, PlacedClip& p, const BridgeClip& c, bool placed, bool line)
{
    const double rate = juce::jmax (1.0, (double) song->sample_rate());
    auto seconds = [rate] (int64_t samples) { return te::TimeDuration::fromSeconds ((double) std::max<int64_t> (0, samples) / rate); };
    // A part of a fade is played beside the gain line, a whole one by Tracktion.
    const auto isPart = [] (int64_t length, const std::array<double, 2>& p) { return length > 0 && (p[0] > 0.0 || p[1] < 1.0); };
    const bool partIn = isPart (c.fade_in, c.fade_in_part), partOut = isPart (c.fade_out, c.fade_out_part);
    if (placed)
    {
        // Fades go first: Tracktion shortens each to fit beside the other.
        clip.setFadeIn ({});
        clip.setFadeOut ({});
        if (clip.isLooping())
            clip.disableLooping();
        clip.setPosition (positionOf (c, rate));
        // Looped: the reader goes round inside the clip, with no join.
        if (c.loop_length > 0)
            clip.setLoopRange ({ te::TimePosition::fromSeconds ((double) c.loop_start / rate), seconds (c.loop_length) });
        // Fades: the same four curves the model draws and tests (bl-model clips.rs).
        clip.setFadeInType (fadeCurve (c.fade_in_shape));
        clip.setFadeOutType (fadeCurve (c.fade_out_shape));
        clip.setFadeIn (seconds (partIn ? 0 : c.fade_in));
        clip.setFadeOut (seconds (partOut ? 0 : c.fade_out));
    }
    clip.setGainDB ((float) c.gain_db);
    if (! line)
        return;
    // Its gain line, when it has one: a plugin of its own, and a new one for
    // a new line, since the old one is being read while it plays.
    if (p.line != nullptr)
        std::exchange (p.line, nullptr)->deleteFromParent();
    if (c.gain_line.empty() && ! partIn && ! partOut)
        return;
    p.line = newPlugin<ClipGainPlugin> (edit);
    if (auto* g = dynamic_cast<ClipGainPlugin*> (p.line.get()))
        if (auto* list = clip.getPluginList())
        {
            g->setLine (std::vector<float> (c.gain_line.begin(), c.gain_line.end()),
                        c.gain_line_step, c.gain_line_origin, rate);
            const auto from = (double) c.start, to = (double) (c.start + c.length);
            if (partIn)
                g->setFade ({ from, from + (double) c.fade_in, c.fade_in_part[0], c.fade_in_part[1], fadeCurve (c.fade_in_shape), false });
            if (partOut)
                g->setFade ({ to - (double) c.fade_out, to, c.fade_out_part[0], c.fade_out_part[1], fadeCurve (c.fade_out_shape), true });
            list->insertPlugin (p.line, -1, nullptr);
        }
}

/** Notes count from the clip's content origin (start less offset), as the
    model keeps them, so trims and splits move the window only. */
void EditBinder::setMidiClip (te::MidiClip& clip, PlacedClip& p, const BridgeClip& c, const BridgeClipChange& ch)
{
    if (ch.placed)
        clip.setPosition (positionOf (c, juce::jmax (1.0, (double) song->sample_rate())));
    auto& seq = clip.getSequence();
    const auto at = std::min ((size_t) ch.notes_at, p.notes.size());
    const auto out = std::min ((size_t) ch.notes_out, p.notes.size() - at);
    if (out > 0 && out == p.notes.size())
        seq.removeAllNotes (nullptr); // all of them: at once
    else
        for (size_t k = 0; k < out; ++k)
            seq.state.removeChild (p.notes[at + k], nullptr);
    p.notes.erase (p.notes.begin() + (std::ptrdiff_t) at, p.notes.begin() + (std::ptrdiff_t) (at + out));
    std::vector<juce::ValueTree> in;
    in.reserve (ch.notes_in);
    for (size_t k = 0; k < ch.notes_in && at + k < c.notes.size(); ++k)
    {
        const auto& n = c.notes[at + k];
        if (auto* note = seq.addNote ((int) n.pitch, te::BeatPosition::fromBeats (n.start_beats),
                                      te::BeatDuration::fromBeats (n.length_beats), (int) n.velocity, 0, nullptr))
            in.push_back (note->state);
        else
            in.emplace_back();
    }
    p.notes.insert (p.notes.begin() + (std::ptrdiff_t) at, in.begin(), in.end());
}

bool EditBinder::foreignClips() const
{
    for (const auto& r : rows)
        if (auto* at = dynamic_cast<te::AudioTrack*> (r.track.get()); at != nullptr && at->getClips().size() > (int) r.clips.size())
            return true;
    return false;
}

/** Clips whose file wasn't there may have one by now, and a finished take
    leaves Tracktion's own clip of it beside the song's. */
void EditBinder::tidyClips (const AssetResolver& resolve)
{
    files.clear();
    for (size_t i = 0; i < rows.size(); ++i)
    {
        auto* at = dynamic_cast<te::AudioTrack*> (rows[i].track.get());
        if (at == nullptr)
            continue;
        int ours = 0;
        std::optional<rust::Vec<BridgeClip>> clips; // asked for once, and only if one is missing
        for (size_t k = 0; k < rows[i].clips.size(); ++k)
        {
            if (rows[i].clips[k].clip == nullptr)
            {
                if (! clips)
                    clips = song->clips (i);
                if (k < clips->size())
                    placeClip (i, k, (*clips)[k], resolve);
            }
            ours += rows[i].clips[k].clip != nullptr ? 1 : 0;
        }
        if (at->getClips().size() == ours)
            continue;
        for (int k = at->getClips().size(); --k >= 0;)
        {
            auto* c = at->getClips()[k];
            const auto& mine = rows[i].clips;
            if (std::none_of (mine.begin(), mine.end(), [c] (const PlacedClip& p) { return p.clip.get() == c; }))
                c->removeFromParent();
        }
    }
    files.clear();
}

te::AudioFadeCurve::Type EditBinder::fadeCurve (const rust::String& shape)
{
    const auto s = toJuce (shape);
    if (s == "linear")  return te::AudioFadeCurve::linear;
    if (s == "concave") return te::AudioFadeCurve::concave;
    if (s == "s-curve") return te::AudioFadeCurve::sCurve;
    return te::AudioFadeCurve::convex; // the model's default, and anything unknown
}

MeterReading EditBinder::meterForNode (size_t index) const
{
    if (index >= rows.size() || rows[index].tap == nullptr)
        return meter_bank_new (0)->reading (0);
    return rows[index].tap->bank->reading (0);
}

MeterReading EditBinder::masterMeter() const
{
    return master.tap != nullptr ? master.tap->bank->reading (0) : meter_bank_new (0)->reading (0);
}

float EditBinder::reductionFor (size_t index, size_t slot) const
{
    if (auto* d = dynamic_cast<DspPlugin*> (insertPlugin (index, slot)))
        return d->getReductionDb();
    return 0.0f;
}

static std::vector<float> modulationOf (tracktion::Plugin* p, size_t settings)
{
    std::vector<float> at (settings, -1.0f);
    for (size_t k = 0; k < settings; ++k)
    {
        if (auto* d = dynamic_cast<DspPlugin*> (p))
            at[k] = d->getModulated (k);
        else if (auto* i = dynamic_cast<InstrumentPlugin*> (p))
            at[k] = i->getModulated (k);
    }
    return at;
}

std::vector<float> EditBinder::modulationFor (size_t index, int slot, size_t settings) const
{
    if (slot < 0)
        return modulationOf (index < rows.size() ? rows[index].instrument.plugin.get() : nullptr, settings);
    return modulationOf (insertPlugin (index, (size_t) slot), settings);
}

std::vector<float> EditBinder::masterModulationFor (size_t slot, size_t settings) const
{
    return modulationOf (slot < master.inserts.size() ? master.inserts[slot].plugin.get() : nullptr, settings);
}

/** Switch each plugin on or off: its own bypass, and low latency mode's.
    Only what differs is touched, so nothing flickers on the way. */
bool EditBinder::settlePlugins (bool recording)
{
    const auto& nodes = song->nodes();
    const auto count = std::min (nodes.size(), rows.size());
    lowLatencyReport = {};
    // Monitored: the armed tracks and every stack above them; all when none is armed.
    std::vector<bool> watched (count, false);
    if (lowLatency)
    {
        bool anyArmed = false;
        for (size_t i = 0; i < count; ++i)
            if (nodes[i].armed && nodes[i].active)
            {
                anyArmed = true;
                for (int k = (int) i, guard = 0; k >= 0 && (size_t) k < count && guard < 64; k = nodes[(size_t) k].parent, ++guard)
                    watched[(size_t) k] = true;
            }
        if (! anyArmed)
            std::fill (watched.begin(), watched.end(), true);
    }

    // What Tracktion leaves out of the graph when it's bypassed, delay and all.
    auto* behaviour = dynamic_cast<EngineBehaviour*> (&edit.engine.getEngineBehaviour());
    bool newGraph = false, waits = false;
    if (behaviour != nullptr && behaviour->bypassedLeaveGraph != lowLatency)
    {
        if (recording)
            waits = true;
        else
        {
            behaviour->bypassedLeaveGraph = lowLatency;
            newGraph = true;
        }
    }
    const bool leaves = behaviour != nullptr && behaviour->bypassedLeaveGraph;

    auto turn = [] (const te::Plugin::Ptr& p, bool on) { if (p != nullptr && p->isEnabled() != on) p->setEnabled (on); };
    // Returns the delay a chain adds before low latency mode and after it.
    auto settle = [&] (Row& r, const rust::Vec<BridgeInsert>& list, bool watch, const juce::String& where)
    {
        std::pair<double, double> delay;
        for (size_t s = 0; s < r.inserts.size() && s < list.size(); ++s)
        {
            auto& slot = r.inserts[s];
            if (slot.plugin == nullptr)
                continue;
            const auto late = slot.plugin->getLatencySeconds();
            const bool cut = watch && late > 0.0 && ! list[s].bypass;
            const bool on = ! list[s].bypass && ! cut;
            auto* own = dynamic_cast<DspPlugin*> (slot.plugin.get());
            // On the master there's nothing to stay in time with: a bypassed
            // plugin of ours costs no delay. (Every new song has one there.)
            const bool out = own != nullptr && late > 0.0 && ! on && (&r == &master || lowLatency);
            // Its delay would come or go, and with it the sound the player
            // plays to: not during a take.
            const bool movesDelay = own != nullptr ? own->isLeftOut() != out
                                                   : late > 0.0 && leaves && slot.plugin->isEnabled() != on;
            if (recording && movesDelay)
                waits = true;
            else
            {
                if (own != nullptr)
                {
                    newGraph = newGraph || own->isLeftOut() != out;
                    own->setLeftOut (out);
                    if (own->isBypassed() != (! on && late > 0.0 && ! out))
                        own->setBypassed (! own->isBypassed());
                }
                turn (slot.plugin, on || (own != nullptr && own->isBypassed()));
            }
            if (cut && lowLatencyReport.changed.size() < 256)
                lowLatencyReport.changed.add (where + ": " + slot.plugin->getName());
            const bool inGraph = own != nullptr ? ! own->isLeftOut() : slot.plugin->isEnabled() || ! leaves;
            delay.first += list[s].bypass && own != nullptr && &r == &master ? 0.0 : late;
            delay.second += inGraph ? late : 0.0;
            // Bypassed, the trim goes too: bypass compares with the dry sound.
            // The tap listens on, so a blend is right once it's on again.
            turn (slot.trim, slot.plugin->isEnabled());
            if (slot.shared != nullptr)
                slot.shared->setBypassed (! slot.plugin->isEnabled());
        }
        return delay;
    };
    std::vector<std::pair<double, double>> delays (count);
    for (size_t i = 0; i < count; ++i)
    {
        delays[i] = settle (rows[i], nodes[i].inserts, watched[i], toJuce (nodes[i].name));
        if (! nodes[i].instrument.empty())
            turn (rows[i].instrument.plugin, ! nodes[i].instrument[0].bypass);
    }
    const auto onMaster = settle (master, song->settings().master_inserts, lowLatency, "Master");
    if (lowLatency)
    {
        // Everything is lined up with the slowest path to the master, so
        // that one's delay is what anyone monitoring hears, wherever it is.
        std::pair<double, double> worst;
        for (size_t i = 0; i < count; ++i)
        {
            std::pair<double, double> path;
            for (int k = (int) i, guard = 0; k >= 0 && (size_t) k < count && guard < 64; k = nodes[(size_t) k].parent, ++guard)
            {
                path.first += delays[(size_t) k].first;
                path.second += delays[(size_t) k].second;
            }
            worst = { std::max (worst.first, path.first), std::max (worst.second, path.second) };
        }
        lowLatencyReport.beforeMs = 1000.0 * (worst.first + onMaster.first);
        lowLatencyReport.afterMs = 1000.0 * (worst.second + onMaster.second);
    }
    if (newGraph)
        edit.restartPlayback();
    return ! waits;
}

tracktion::Plugin* EditBinder::insertPlugin (size_t index, size_t slot) const
{
    return index < rows.size() && slot < rows[index].inserts.size() ? rows[index].inserts[slot].plugin.get() : nullptr;
}

float EditBinder::masterReductionFor (size_t slot) const
{
    if (slot < master.inserts.size())
        if (auto* d = dynamic_cast<DspPlugin*> (master.inserts[slot].plugin.get()))
            return d->getReductionDb();
    return 0.0f;
}

te::Track* EditBinder::trackForNodeId (const juce::String& nodeId) const
{
    for (const auto& r : rows)
        if (r.id == nodeId)
            return r.track.get();
    return nullptr;
}

void EditBinder::keepRecorded (const std::vector<juce::String>& nodeIds)
{
    bool again = false;
    for (auto& r : rows)
        if (auto* seam = dynamic_cast<SeamPlugin*> (r.seam.get()))
        {
            const bool stays = std::find (nodeIds.begin(), nodeIds.end(), r.id) != nodeIds.end();
            const auto* t = dynamic_cast<te::AudioTrack*> (r.track.get());
            // With clips it's there anyway.
            again |= seam->stay (stays) && stays && t != nullptr && t->getClips().isEmpty();
        }
    if (again)
        edit.restartPlayback();
}

//==============================================================================
/** A slot's key for keeping state (ADR-0006): the insert's own id, which it
    keeps as it moves; in songs from before ids, its kind and which of that
    kind it is on the strip. */
juce::String EditBinder::slotKey (const rust::Vec<BridgeInsert>& list, size_t slot)
{
    const auto uid = std::string (list[slot].uid);
    const auto kind = std::string (list[slot].kind);
    int nth = 0;
    for (size_t k = 0; k < slot; ++k)
        nth += (uid.empty() ? std::string (list[k].kind) == kind : std::string (list[k].uid) == uid) ? 1 : 0;
    return (uid.empty() ? "kind:" + juce::String (kind) : "uid:" + juce::String (uid)) + "#" + juce::String (nth);
}

/** Before a plugin goes: remember its state and whether its window is open,
    for when it's made again (its track rebuilt, or the edit undone). */
void EditBinder::stash (Slot& slot, const BridgeInsert& ins, const juce::String& key)
{
    if (slot.plugin == nullptr || ! isKept (ins))
        return;
    slot.plugin->flushPluginStateToValueTree();
    Kept k;
    k.tree = slot.plugin->state.createCopy();
    te::AutomationCurve::removeAllAutomationCurvesRecursively (k.tree); // the song has them
    k.windowOpen = slot.plugin->windowState != nullptr && slot.plugin->windowState->isWindowShowing();
    k.hash = slot.hash;
    k.unloaded = slot.unloaded;
    k.age = ++keptAge;
    kept[stashFor + "/" + key] = std::move (k);
    if (kept.size() > maxKept) // the oldest goes
        kept.erase (std::min_element (kept.begin(), kept.end(),
                                      [] (const auto& a, const auto& b) { return a.second.age < b.second.age; }));
}

void EditBinder::stashInserts (Row& r, const juce::String& nodeId, const rust::Vec<BridgeInsert>& list)
{
    for (size_t s = 0; s < r.inserts.size() && s < list.size(); ++s)
        stash (r.inserts[s], list[s], nodeId + "/" + slotKey (list, s));
}

void EditBinder::stashRow (size_t row)
{
    const auto& nodes = song->nodes();
    if (row >= nodes.size())
        return;
    stashInserts (rows[row], rows[row].id, nodes[row].inserts);
    if (! nodes[row].instrument.empty())
        stash (rows[row].instrument, nodes[row].instrument[0], rows[row].id + "/inst");
}

/** A state tree fits a plugin when it's the same type of plugin. */
static bool fits (const juce::ValueTree& tree, const te::Plugin& p)
{
    return tree.isValid() && tree.hasType (p.state.getType())
        && tree[te::IDs::type].toString() == p.state[te::IDs::type].toString();
}

/** A plugin just made: its state from memory, or the song's. */
void EditBinder::unstash (Slot& slot, const BridgeInsert& ins, const juce::String& key)
{
    if (slot.plugin == nullptr)
        return;
    const auto hash = toJuce (ins.state);
    bool reopen = false;
    if (auto it = kept.find (toJuce (song->alternate()) + "/" + key); it != kept.end())
    {
        reopen = it->second.windowOpen;
        // Memory wins unless the song brings a different state (a Version
        // restored, a collaborator's save).
        if (hash.isEmpty() || hash == it->second.hash)
        {
            if (fits (it->second.tree, *slot.plugin))
                slot.plugin->restorePluginStateFromValueTree (it->second.tree);
            // Settings that weren't there are looked for again.
            slot.hash = it->second.unloaded ? juce::String() : it->second.hash;
        }
        kept.erase (it);
    }
    loadState (slot, hash);
    if (reopen)
    {
        slot.plugin->showWindowExplicitly();
        watch (*slot.plugin);
    }
}

/** The song's state for a plugin, if that isn't what it has. */
void EditBinder::loadState (const Slot& slot, const juce::String& hash) const
{
    if (hash.isEmpty())
        slot.unloaded = false; // the song names none, so there's none to lose
    if (slot.plugin == nullptr || hash.isEmpty() || hash == slot.hash || ! stateLoader)
        return;
    slot.hash = hash;
    const auto bytes = stateLoader (hash);
    const auto tree = bytes.isEmpty() ? juce::ValueTree() : juce::ValueTree::readFromData (bytes.getData(), bytes.getSize());
    const bool loaded = fits (tree, *slot.plugin);
    slot.unloaded = ! loaded;
    if (loaded)
        slot.plugin->restorePluginStateFromValueTree (tree);
    else if (bytes.getSize() > 0)
        log_warn (("a kept plugin state doesn't fit " + slot.plugin->getName() + "; it opens at its defaults").toStdString());
}

/** Every installed plugin there is now, with where it sits. */
template <typename Fn>
void EditBinder::forEachKept (Fn&& fn) const
{
    auto inserts = [&] (const Row& r, const juce::String& id, const rust::Vec<BridgeInsert>& list)
    {
        for (size_t s = 0; s < r.inserts.size() && s < list.size(); ++s)
            if (r.inserts[s].plugin != nullptr && isKept (list[s]))
                fn (id, (int) s, r.inserts[s]);
    };
    const auto& nodes = song->nodes();
    inserts (master, "master", song->settings().master_inserts);
    for (size_t i = 0; i < rows.size() && i < nodes.size(); ++i)
    {
        inserts (rows[i], rows[i].id, nodes[i].inserts);
        if (rows[i].instrument.plugin != nullptr && ! nodes[i].instrument.empty() && isKept (nodes[i].instrument[0]))
            fn (rows[i].id, -1, rows[i].instrument);
    }
}

std::vector<EditBinder::PluginState> EditBinder::collectPluginStates()
{
    std::vector<PluginState> out;
    forEachKept ([&] (const juce::String& id, int slot, const Slot& s)
    {
        // Its defaults, or no plugin to ask: the song keeps what it has.
        if (auto* shell = dynamic_cast<te::ExternalPlugin*> (s.plugin.get()); s.unloaded || (shell != nullptr && shell->isMissing()))
            return;
        s.plugin->flushPluginStateToValueTree();
        juce::MemoryOutputStream mo;
        auto tree = s.plugin->state.createCopy();
        te::AutomationCurve::removeAllAutomationCurvesRecursively (tree); // the song has them
        tree.writeToStream (mo);
        out.push_back ({ id, slot, mo.getMemoryBlock() });
    });
    return out;
}

void EditBinder::noteKeptHash (const juce::String& nodeId, int slot, const juce::String& hash)
{
    forEachKept ([&] (const juce::String& id, int at, const Slot& s)
    {
        if (id == nodeId && at == slot)
        {
            s.hash = hash;
            s.unloaded = false;
        }
    });
    song->note_state (toRust (nodeId), slot, toRust (hash)); // so going back to others is seen as a change
}

std::vector<EditBinder::Place> EditBinder::unloadedStates() const
{
    std::vector<Place> out;
    forEachKept ([&] (const juce::String& id, int slot, const Slot& s)
    {
        if (s.unloaded)
            out.push_back ({ id, slot });
    });
    return out;
}

bool EditBinder::loadAgain (const juce::String& nodeId, int slot)
{
    bool there = false;
    forEachKept ([&] (const juce::String& id, int at, const Slot& s)
    {
        if (id != nodeId || at != slot)
            return;
        if (s.unloaded)
            loadState (s, std::exchange (s.hash, {}));
        there = ! s.unloaded;
    });
    return there;
}

bool EditBinder::keepAsItIs (const juce::String& nodeId, int slot)
{
    bool was = false;
    forEachKept ([&] (const juce::String& id, int at, const Slot& s)
    {
        if (id == nodeId && at == slot)
            was = std::exchange (s.unloaded, false);
    });
    return was;
}

void EditBinder::movedByHand (te::Plugin& p)
{
    bool was = false;
    forEachKept ([&] (const juce::String&, int, const Slot& s)
    {
        if (s.plugin.get() == &p)
            was = std::exchange (s.unloaded, false) || was;
    });
    if (was && onKeptAsItIs != nullptr)
        onKeptAsItIs();
}

te::Plugin* EditBinder::keptPlugin (const juce::String& nodeId, int slot) const
{
    te::Plugin* found = nullptr;
    forEachKept ([&] (const juce::String& id, int at, const Slot& s)
    {
        if (id == nodeId && at == slot)
            found = s.plugin.get();
    });
    return found;
}

size_t EditBinder::getNumKeptPlugins() const
{
    size_t n = 0;
    forEachKept ([&] (const juce::String&, int, const Slot&) { ++n; });
    return n;
}

bool EditBinder::openPluginWindow (const juce::String& nodeId, int slot)
{
    if (auto* p = keptPlugin (nodeId, slot))
    {
        p->showWindowExplicitly();
        watch (*p);
        auto& seen = seenAt[p->itemID];
        seen.clear();
        for (auto* a : p->getAutomatableParameters())
            seen.push_back (a->getCurrentValue());
        return true;
    }
    return false;
}

//==============================================================================
/** A plugin says when a knob is taken hold of and let go of, and where it
    goes in between. The last place comes a message later than the letting go,
    so that waits for a message of its own. */
struct EditBinder::Watch final : private te::AutomatableParameter::Listener,
                                 private juce::AsyncUpdater
{
    Watch (EditBinder& b, te::Plugin& p) : binder (b), plugin (&p)
    {
        for (auto* a : p.getAutomatableParameters())
        {
            params.push_back (a);
            a->addListener (this);
        }
    }

    ~Watch() override
    {
        cancelPendingUpdate();
        for (auto& a : params)
            a->removeListener (this);
        for (const auto& g : std::exchange (grabs, {}))
            tell (g, false);
    }

    te::Plugin& getPlugin() const   { return *plugin; }
    bool holds (const te::AutomatableParameter& a) const
    {
        return std::any_of (grabs.begin(), grabs.end(), [&a] (const Grab& g) { return g.param == &a; });
    }
    bool isIdle() const   { return grabs.empty(); }
    /** Where a setting was when the hand on it came. */
    std::optional<float> stood (const te::AutomatableParameter& a) const
    {
        for (const auto& g : grabs)
            if (g.param == &a)
                return g.stood;
        return {};
    }

private:
    struct Grab { te::AutomatableParameter* param; float stood; bool ending; };

    void tell (const Grab& g, bool on)
    {
        if (binder.onHand == nullptr)
            return;
        WindowHand h { {}, 0, g.param->paramID, g.param->getCurrentValue(), g.stood, on };
        binder.forEachKept ([&] (const juce::String& id, int at, const Slot& s)
        {
            if (s.plugin == plugin)
            {
                h.nodeId = id;
                h.slot = at;
            }
        });
        if (h.nodeId.isNotEmpty())
            binder.onHand (h);
    }

    void parameterChangeGestureBegin (te::AutomatableParameter& a) override
    {
        for (auto& g : grabs)
            if (g.param == &a)
            {
                g.ending = false;
                return;
            }
        grabs.push_back ({ &a, a.getCurrentValue(), false });
        tell (Grab (grabs.back()), true);
    }

    void parameterChanged (te::AutomatableParameter& a, float) override
    {
        for (const auto& g : grabs)
            if (g.param == &a)
            {
                const Grab held (g);
                binder.movedByHand (*plugin); // it's meant to be like this now
                return tell (held, true);
            }
    }

    void parameterChangeGestureEnd (te::AutomatableParameter& a) override
    {
        for (auto& g : grabs)
            if (g.param == &a)
                g.ending = true;
        triggerAsyncUpdate();
    }

    void handleAsyncUpdate() override
    {
        std::vector<Grab> done;
        for (const auto& g : grabs)
            if (g.ending)
                done.push_back (g);
        grabs.erase (std::remove_if (grabs.begin(), grabs.end(), [] (const Grab& g) { return g.ending; }), grabs.end());
        // This may be gone after the last of them.
        for (const auto& g : done)
            tell (g, false);
    }

    void curveHasChanged (te::AutomatableParameter&) override {}

    EditBinder& binder;
    const te::Plugin::Ptr plugin;
    std::vector<te::AutomatableParameter::Ptr> params;
    std::vector<Grab> grabs;
};

void EditBinder::watch (te::Plugin& p)
{
    for (const auto& w : watches)
        if (&w->getPlugin() == &p)
            return;
    watches.push_back (std::make_unique<Watch> (*this, p));
}

void EditBinder::asInSong (te::Plugin& p)
{
    const auto inRow = [&] (Row& r, int row, const rust::Vec<BridgeInsert>& list)
    {
        for (size_t s = 0; s < r.inserts.size() && s < list.size(); ++s)
            if (r.inserts[s].plugin.get() == &p)
            {
                if (list[s].host == 1)
                    setEngineValues (p, list[s]);
                followLanes (&p, row, (int) s);
            }
    };
    const auto& nodes = song->nodes();
    inRow (master, -1, song->settings().master_inserts);
    for (size_t i = 0; i < rows.size() && i < nodes.size(); ++i)
    {
        inRow (rows[i], (int) i, nodes[i].inserts);
        if (rows[i].instrument.plugin.get() == &p)
            followLanes (&p, (int) i, -1);
        for (size_t s = 0; s < rows[i].sends.size(); ++s)
            if (rows[i].sends[s].get() == &p)
                setSend (i, s);
    }
}

void EditBinder::holdSettings (const rust::Vec<BridgeHeld>& held)
{
    if (held.empty() && holding.empty() && watches.empty())
        return;
    std::vector<Holding> now;
    std::vector<const BridgeHeld*> what;
    for (const auto& h : held)
    {
        if (h.row >= (int) rows.size())
            continue;
        auto& r = h.row < 0 ? master : rows[(size_t) h.row];
        const auto slot = (size_t) juce::jmax (0, h.slot);
        Holding x;
        if (h.is_send)
            x.plugin = slot < r.sends.size() ? r.sends[slot] : nullptr;
        else
        {
            x.plugin = h.slot < 0 ? r.instrument.plugin : (slot < r.inserts.size() ? r.inserts[slot].plugin : nullptr);
            if (x.plugin != nullptr)
                x.param = parameterFor (*x.plugin, h.index, toJuce (h.param));
        }
        if (x.plugin == nullptr || (x.param == nullptr && ! h.is_send))
            continue;
        if (const auto h0 = std::find (holding.begin(), holding.end(), x); h0 != holding.end())
            x.was = h0->was;
        else if (x.param != nullptr)
        {
            x.was = x.param->getCurrentExplicitValue();
            for (const auto& w : watches)
                x.was = w->stood (*x.param).value_or (x.was);
        }
        now.push_back (std::move (x));
        what.push_back (&h);
    }
    // First those let go of: their plugin gets all its lines again, and the
    // ones still held then leave theirs.
    const auto had = std::exchange (holding, now);
    std::set<te::Plugin*> done;
    for (const auto& h : had)
        if (std::find (now.begin(), now.end(), h) == now.end())
        {
            if (done.insert (h.plugin.get()).second)
                asInSong (*h.plugin);
            // What moved is the lane; an installed plugin's own value, which
            // the song doesn't have, stays what it was.
            if (h.param != nullptr && dynamic_cast<te::ExternalPlugin*> (h.plugin.get()) != nullptr && h.param->getCurve().getNumPoints() > 0)
                h.param->setParameter (h.was, juce::dontSendNotification);
        }
    for (size_t k = 0; k < now.size(); ++k)
    {
        const auto value = what[k]->value;
        if (now[k].param == nullptr)
        {
            if (auto* send = dynamic_cast<te::AuxSendPlugin*> (now[k].plugin.get()); send != nullptr && ! juce::approximatelyEqual (send->getGainDb(), value))
                send->setGainDb (value);
            continue;
        }
        auto& a = *now[k].param;
        if (a.getCurve().getNumPoints() > 0)
            leaveLine (a);
        // In its own window the plugin says where it is, and may be a
        // message ahead of what was heard of it.
        const bool own = std::any_of (watches.begin(), watches.end(), [&a] (const auto& w) { return w->holds (a); });
        if (! own && ! juce::approximatelyEqual (a.getCurrentValue(), value))
            a.setParameter (value, juce::dontSendNotification);
    }
    // A window that's shut has no hands in it.
    std::vector<std::unique_ptr<Watch>> shut;
    for (size_t k = watches.size(); k-- > 0;)
        if (! isWindowOpen (watches[k]->getPlugin()))
        {
            shut.push_back (std::move (watches[k]));
            watches.erase (watches.begin() + (std::ptrdiff_t) k);
        }
}

bool EditBinder::playLive (const juce::String& nodeId, int pitch, int velocity)
{
    for (auto& r : rows)
        if (r.id == nodeId)
        {
            auto* plugin = r.instrument.plugin.get();
            if (auto* p = dynamic_cast<InstrumentPlugin*> (plugin))
                return p->playLive (pitch, velocity);
            // An installed instrument hears the track's live MIDI.
            if (plugin != nullptr && pitch >= 0 && pitch < 128)
                if (auto* t = dynamic_cast<te::AudioTrack*> (r.track.get()))
                {
                    const auto v = (juce::uint8) juce::jlimit (0, 127, velocity);
                    t->injectLiveMidiMessage (v > 0 ? juce::MidiMessage::noteOn (1, pitch, v)
                                                    : juce::MidiMessage::noteOff (1, pitch),
                                              {});
                    return true;
                }
        }
    return false;
}

void EditBinder::resetMeters()
{
    for (auto& r : rows)
        if (r.tap != nullptr)
            r.tap->bank->reset_all();
    if (master.tap != nullptr)
        master.tap->bank->reset_all();
}

te::Track* EditBinder::trackForNode (size_t index) const
{
    return index < rows.size() ? rows[index].track.get() : nullptr;
}

size_t EditBinder::getNumBoundClips() const noexcept
{
    size_t n = 0;
    for (const auto& r : rows)
        for (const auto& c : r.clips)
            n += c.clip != nullptr ? 1 : 0;
    return n;
}

// Fixed decimals with no "-0.0": float round trips differ slightly by platform.
static juce::String fixed (double v, int decimals)
{
    const double scale = std::pow (10.0, decimals);
    double r = std::round (v * scale) / scale;
    if (r == 0.0) r = 0.0; // turns -0.0 into 0.0
    return juce::String (r, decimals);
}

static juce::String describePlugin (te::Plugin&);
static juce::String describeClip (te::Clip&);

static void describeTrack (te::Track& t, int depth, juce::String& out, bool all)
{
    juce::String kind;
    bool muted = false;

    if (auto ft = dynamic_cast<te::FolderTrack*> (&t))
    {
        kind = ft->isSubmixFolder() ? "submix" : "folder";
        muted = ft->isMuted (false);
    }
    else if (auto at = dynamic_cast<te::AudioTrack*> (&t))
    {
        kind = "audio";
        muted = at->isMuted (false);
    }
    else
    {
        return; // global tracks are not part of the scope tree
    }

    out << juce::String::repeatedString ("  ", depth) << kind << " \"" << t.getName() << "\"";

    if (auto* list = pluginListFor (t))
        for (auto* p : *list)
            if (isFader (p))
            {
                const auto& g = dynamic_cast<GainPlugin*> (p)->getGains();
                out << " vol=" << fixed (juce::jmax (-100.0, g.level_db()), 1) << "dB pan=" << fixed (g.pan(), 2);
            }

    if (muted) out << " M";
    if (auto* o = te::getTrackOutput (t))
        if (auto dest = o->getDestinationTrack())
            out << " -> \"" << dest->getName() << "\"";
    // The plugin chain, only where the binder put something in it (sends,
    // returns, mono, in order around the fader), so plain tracks read as before.
    if (auto* list = pluginListFor (t))
    {
        juce::String chain;
        bool shown = false;
        for (auto p : *list)
        {
            if (auto snd = dynamic_cast<te::AuxSendPlugin*> (p))
            {
                chain << " send(bus " << snd->getBusNumber() << " " << fixed (snd->getGainDb(), 1) << "dB)";
                shown = true;
            }
            else if (auto ret = dynamic_cast<te::AuxReturnPlugin*> (p))
            {
                chain << " return(bus " << ret->busNumber.get() << ")";
                shown = true;
            }
            else if (dynamic_cast<MonoPlugin*> (p) != nullptr)
            {
                chain << " mono";
                shown = true;
            }
            else if (auto d = dynamic_cast<DspPlugin*> (p))
            {
                chain << " " << d->getKind() << (d->isEnabled() && ! d->isBypassed() ? "" : "(bypassed)");
                shown = true;
            }
            else if (isFader (p))
            {
                chain << " |fader|";
            }
        }
        if (shown)
            out << chain;
    }
    out << "\n";

    const auto indent = juce::String::repeatedString ("  ", depth + 1);
    if (all)
        if (auto* list = pluginListFor (t))
            for (auto p : *list)
                // A pair that does nothing is as good as none.
                if (auto* m = dynamic_cast<MatchPlugin*> (p); m == nullptr || ! m->isIdle())
                    out << indent << describePlugin (*p) << "\n";
    if (auto at = dynamic_cast<te::AudioTrack*> (&t))
    {
        // By start; clips that start together, by the rest of their line, so
        // the order they were made in doesn't show.
        std::vector<std::pair<double, juce::String>> lines;
        for (auto c : at->getClips())
        {
            const auto start = c->getPosition().getStart().inSeconds();
            lines.emplace_back (std::round (start * 1000.0),
                                "clip \"" + c->getName() + "\" at=" + fixed (start, 3) + "s len="
                                    + fixed (c->getPosition().getLength().inSeconds(), 3) + "s"
                                    + (all ? describeClip (*c) : juce::String()));
        }
        std::sort (lines.begin(), lines.end());
        for (const auto& l : lines)
            out << indent << l.second << "\n";
    }

    for (auto child : t.getAllSubTracks (false))
        describeTrack (*child, depth + 1, out, all);
}

static juce::String describePlugin (te::Plugin& p)
{
    juce::String out;
    out << "[" << p.getPluginType() << " " << p.getName() << (p.isEnabled() ? "" : " off");
    // Its settings, as it plays them.
    bool follows = false;
    for (auto* a : p.getAutomatableParameters())
    {
        const auto points = a->getCurve().state;
        double sum = 0.0;
        for (int k = 0; k < points.getNumChildren(); ++k)
            sum += (1 + k % 97) * ((double) points.getChild (k)[te::IDs::t] + (double) points.getChild (k)[te::IDs::v]);
        out << " " << a->paramID << "=" << fixed (a->getCurrentExplicitValue(), 4);
        if (points.getNumChildren() > 0)
            out << " lane " << points.getNumChildren() << " points " << fixed (sum, 2);
        follows = follows || points.getNumChildren() > 0;
    }
    // And what isn't a parameter: everything it writes down but its id.
    p.flushPluginStateToValueTree();
    // Nor a send's level: it's above, and only written once it's been changed.
    static const juce::Identifier sendLevel ("auxSendSliderPos");
    juce::StringArray props;
    // What follows a lane is written down as it moves: those were said above.
    for (int k = 0; k < (follows ? 0 : p.state.getNumProperties()); ++k)
        if (const auto name = p.state.getPropertyName (k); name != te::IDs::id && name != te::IDs::sidechainSourceID && name != te::IDs::enabled && name != sendLevel)
        {
            const auto& v = p.state[name];
            props.add (name.toString() + ":" + (v.isDouble() ? fixed ((double) v, 4) : v.toString().substring (0, 80)));
        }
    props.sort (false);
    out << " {" << props.joinIntoString (", ") << "}";
    if (auto* d = dynamic_cast<DspPlugin*> (&p))
        out << " " << d->describe();
    if (auto* i = dynamic_cast<InstrumentPlugin*> (&p))
        out << " " << i->describe();
    if (auto* m = dynamic_cast<MatchPlugin*> (&p))
        out << " " << m->describe();
    if (auto* g = dynamic_cast<GainPlugin*> (&p))
        out << " " << fixed (juce::jmax (-100.0, g->getGains().level_db()), 4) << " " << fixed (g->getGains().pan(), 4) << toJuce (g->getGains().describe());
    if (p.getSidechainSourceID().isValid())
    {
        auto* source = te::findTrackForID (p.edit, p.getSidechainSourceID());
        out << " keyed from \"" << (source != nullptr ? source->getName() : juce::String ("?")) << "\"";
    }
    out << " wires " << p.getNumWires() << "]";
    return out;
}

static juce::String describeClip (te::Clip& c)
{
    juce::String out;
    out << " from=" << fixed (c.getPosition().getOffset().inSeconds(), 4);
    if (auto* w = dynamic_cast<te::WaveAudioClip*> (&c))
    {
        out << " file=" << w->getCurrentSourceFile().getFileName() << " gain=" << fixed (w->getGainDB(), 2) << " fades=" << fixed (w->getFadeIn().inSeconds(), 4) << "/"
            << (int) w->getFadeInType() << " " << fixed (w->getFadeOut().inSeconds(), 4) << "/" << (int) w->getFadeOutType();
        if (w->isLooping())
            out << " loop=" << fixed (w->getLoopStart().inSeconds(), 4) << "+" << fixed (w->getLoopLength().inSeconds(), 4);
        if (auto* list = w->getPluginList())
            for (auto* p : *list)
                if (auto* g = dynamic_cast<ClipGainPlugin*> (p))
                    out << " line " << g->describe();
    }
    if (auto* m = dynamic_cast<te::MidiClip*> (&c))
    {
        juce::StringArray notes;
        for (auto* n : m->getSequence().getNotes())
            notes.add (juce::String (n->getNoteNumber()) + "@" + fixed (n->getStartBeat().inBeats(), 4) + "+"
                       + fixed (n->getLengthBeats().inBeats(), 4) + "v" + juce::String (n->getVelocity()));
        notes.sort (false);
        out << " notes " << notes.joinIntoString (" ");
    }
    return out;
}

static juce::String describeEdit (te::Edit&, bool all);

juce::String EditBinder::describe (te::Edit& edit)      { return describeEdit (edit, false); }
juce::String EditBinder::describeAll (te::Edit& edit)   { return describeEdit (edit, true); }
juce::String EditBinder::describeClock() const          { return toJuce (preview->clock->describe()); }

static juce::String describeEdit (te::Edit& edit, bool all)
{
    juce::String out;
    out << "song ";
    const auto place = [] (te::BeatPosition b) { return b.inBeats() > 0 ? " @" + juce::String (b.inBeats(), 4) + " " : juce::String(); };
    for (auto* t : edit.tempoSequence.getTempos())
        out << place (t->startBeatNumber) << juce::String (t->getBpm(), all ? 6 : 1);
    out << " BPM ";
    for (auto* m : edit.tempoSequence.getTimeSigs())
        out << place (m->startBeatNumber) << m->numerator.get() << "/" << m->denominator.get();
    out << ", click " << (! edit.clickTrackEnabled ? "off" : edit.clickTrackRecordingOnly ? "recording" : "always")
        << ", count-in " << edit.getNumCountInBeats() << " beats";
    const auto cycle = edit.getTransport().getLoopRange();
    if (! cycle.isEmpty())
        out << ", cycle " << juce::String (cycle.getStart().inSeconds(), 9) << " to " << juce::String (cycle.getEnd().inSeconds(), 9) << " s";
    out << "\n";
    for (auto p : edit.getMasterPluginList().getPlugins())
        if (dynamic_cast<MonoPlugin*> (p) != nullptr)
            out << "master mono\n";
    if (all)
    {
        for (auto p : edit.getMasterPluginList().getPlugins())
            if (auto* m = dynamic_cast<MatchPlugin*> (p); m == nullptr || ! m->isIdle())
                out << "master " << describePlugin (*p) << "\n";
        out << "click volume " << fixed (edit.getClickTrackVolume(), 4) << " sounds \""
            << EditBinder::clickSound (edit.engine, true) << "\"\n";
    }
    for (auto t : te::getTopLevelTracks (edit))
        describeTrack (*t, 0, out, all);
    return out;
}

} // namespace bl
