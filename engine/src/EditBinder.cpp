// SPDX-License-Identifier: GPL-3.0-or-later
#include "EditBinder.h"
#include "ClipGainPlugin.h"
#include "DspPlugin.h"
#include "InstrumentPlugin.h"
#include "MatchPlugin.h"
#include "MonoPlugin.h"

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

EditBinder::EditBinder (te::Edit& e) : edit (e) {}

static te::PluginList* pluginListFor (te::Track& t)
{
    if (auto at = dynamic_cast<te::AudioTrack*> (&t))  return &at->pluginList;
    if (auto ft = dynamic_cast<te::FolderTrack*> (&t)) return &ft->pluginList;
    return nullptr;
}

static te::VolumeAndPanPlugin* volumePluginFor (te::Track& t)
{
    if (auto at = dynamic_cast<te::AudioTrack*> (&t))  return at->getVolumePlugin();
    if (auto ft = dynamic_cast<te::FolderTrack*> (&t)) return ft->getVolumePlugin();
    return nullptr;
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

/** Tempo, meter, metronome and count-in from the song (bl-model song.rs). */
/** The plugin for one insert, or null when this engine can't make it. */
/** An instrument track's instrument: a stock one (bl-dsp), or nothing. */
/** An installed plugin by "Format:Name" (or a bare name, as for
    Stripline), from the last scan; null when this computer doesn't have it. */
static tracktion::Plugin::Ptr findInstalled (tracktion::Edit& edit, const rust::String& hostName, bool instrument)
{
    const auto want = juce::String (std::string (hostName));
    const auto format = want.containsChar (':') ? want.upToFirstOccurrenceOf (":", false, false) : juce::String();
    const auto name = want.containsChar (':') ? want.fromFirstOccurrenceOf (":", false, false) : want;
    for (const auto& d : edit.engine.getPluginManager().knownPluginList.getTypes())
        if (d.name.equalsIgnoreCase (name) && d.isInstrument == instrument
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

static double bpmOf (tracktion::Edit& edit)
{
    if (auto* t = edit.tempoSequence.getTempo (0))
        return t->getBpm();
    return 120.0;
}

/** How long a bar is, in quarter notes: what modulators count bars by. */
static double quartersPerBarOf (tracktion::Edit& edit)
{
    if (auto* t = edit.tempoSequence.getTimeSig (0))
        return 4.0 * t->numerator / juce::jmax (1, t->denominator.get());
    return 4.0;
}

static std::vector<BridgeModulator> modulatorsOf (const BridgeInsert& ins)
{
    return { ins.modulators.begin(), ins.modulators.end() };
}

/** MIDI FX in front of an installed instrument, or null if none play. */
static tracktion::Plugin::Ptr makeMidiFx (tracktion::Edit& edit, const BridgeNode& n)
{
    auto fx = midiFxOf (n);
    if (fx.empty())
        return {};
    if (auto p = edit.getPluginCache().createNewPlugin (InstrumentPlugin::xmlTypeName, {}))
        if (auto* i = dynamic_cast<InstrumentPlugin*> (p.get()))
        {
            i->setupMidiOnly (std::move (fx), bpmOf (edit));
            return p;
        }
    return {};
}

static tracktion::Plugin::Ptr makeInstrument (tracktion::Edit& edit, const BridgeNode& n)
{
    const auto& ins = n.instrument[0];
    if (ins.host == 2)
        return findInstalled (edit, ins.host_name, true); // its MIDI FX: makeMidiFx
    if (ins.host != 0)
        return {};
    auto fx = midiFxOf (n);
    const auto bpm = bpmOf (edit);
    if (auto p = edit.getPluginCache().createNewPlugin (InstrumentPlugin::xmlTypeName, {}))
        if (auto* i = dynamic_cast<InstrumentPlugin*> (p.get()))
        {
            i->setup (juce::String (std::string (ins.kind)),
                      std::vector<float> (ins.values.begin(), ins.values.end()), std::move (fx), bpm);
            i->setModulators (modulatorsOf (ins), quartersPerBarOf (edit));
            return p;
        }
    return {};
}

static tracktion::Plugin::Ptr makeInsert (tracktion::Edit& edit, const BridgeInsert& ins)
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
                    d->setMatching (ins.gain_match, ins.delta);
                    d->setModulators (modulatorsOf (ins), bpmOf (edit), quartersPerBarOf (edit));
                    return p;
                }
            return {};
        case 1: // one of the engine's effects: settings by state property
        {
            auto p = cache.createNewPlugin (juce::String (std::string (ins.host_name)), {});
            if (p == nullptr)
                return {};
            // Through the plugin's own restore, so its parameters (not just
            // its stored values) pick the settings up.
            if (auto* aw = dynamic_cast<te::AirWindowsPlugin*> (p.get()))
            {
                // Airwindows: one 0..1 parameter per setting, in the
                // catalogue's order (Dry/Wet left out on both sides).
                for (int k = 0; k < aw->parameters.size() && (size_t) k < ins.values.size(); ++k)
                    aw->parameters[k]->setParameter (juce::jlimit (0.0f, 1.0f, ins.values[(size_t) k]),
                                                     juce::dontSendNotification);
                return p;
            }
            juce::ValueTree v (tracktion::IDs::PLUGIN);
            for (size_t k = 0; k < ins.ids.size() && k < ins.values.size(); ++k)
                v.setProperty (juce::Identifier (juce::String (std::string (ins.ids[k]))),
                               (double) ins.values[k], nullptr);
            p->restorePluginStateFromValueTree (v);
            return p;
        }
        case 2: // an installed plugin, when a scan has found it; not
                // installed here, the slot stays and the sound passes
            return findInstalled (edit, ins.host_name, false);
        default:
            return {};
    }
}

static juce::String slotKey (const rust::Vec<BridgeInsert>& list, size_t slot);

static void applySettings (te::Edit& edit, const BridgeSettings& s)
{
    if (auto* tempo = edit.tempoSequence.getTempo (0))
        tempo->setBpm (s.tempo_bpm);
    if (auto* sig = edit.tempoSequence.getTimeSig (0))
    {
        sig->numerator = (int) s.meter_beats;
        sig->denominator = (int) s.meter_unit;
    }
    edit.clickTrackEnabled = s.click != 0;
    edit.clickTrackRecordingOnly = s.click == 1;
    edit.clickTrackEmphasiseBars = true;
    // Tracktion plays the click between -14 and 0 dB; the rest of the
    // level (down to -60, up to +6) goes into its own sounds, written
    // quieter or louder (M1 gap).
    const auto level = juce::jlimit (-60.0f, 6.0f, std::isfinite (s.click_level_db) ? (float) s.click_level_db : 0.0f);
    const auto volume = juce::jlimit (juce::Decibels::gainToDecibels (0.2f), 0.0f, level); // its own floor
    EditBinder::setClickSounds (edit.engine, level - volume);
    edit.setClickTrackVolume (juce::Decibels::decibelsToGain (volume));
    edit.setCountInMode (s.count_in_bars == 0 ? te::Edit::CountIn::none
                       : s.count_in_bars == 1 ? te::Edit::CountIn::oneBar
                                              : te::Edit::CountIn::twoBar);

    // The master's own chain, in order: its inserts, the master fader, the
    // mono check, then the meter (added by rebuild). Tracktion's master
    // volume comes after the whole list, which would put the fader after the
    // meter, so it stays at 0 dB and the fader is a volume plugin of ours.
    // The master survives rebuilds: take away last time's first.
    static const juce::Identifier ours ("blMasterFader");
    auto& master = edit.getMasterPluginList();
    for (auto p : master.getPlugins())
        if (dynamic_cast<MonoPlugin*> (p) != nullptr || p->state.getProperty (ours, false))
            p->deleteFromParent();
    static const juce::Identifier slotId ("blSlot");
    for (size_t k = 0; k < s.master_inserts.size(); ++k)
        if (const auto& ins = s.master_inserts[k]; auto p = makeInsert (edit, ins))
        {
            p->state.setProperty (ours, true, nullptr);
            p->state.setProperty (slotId, (int) k, nullptr);
            master.insertPlugin (p, -1, nullptr);
            p->setEnabled (! ins.bypass);
        }
    if (auto vol = edit.getMasterVolumePlugin())
        vol->setVolumeDb (0.0f);
    if (auto p = edit.getPluginCache().createNewPlugin (te::VolumeAndPanPlugin::xmlTypeName, {}))
        if (auto* vp = dynamic_cast<te::VolumeAndPanPlugin*> (p.get()))
        {
            vp->state.setProperty (ours, true, nullptr);
            vp->setVolumeDb ((float) juce::jmax (-100.0, s.master_fader_db)); // its floor is -100 dB
            vp->setPan (0.0f);
            master.insertPlugin (p, -1, nullptr);
        }
    if (s.master_mono)
        if (auto mono = edit.getPluginCache().createNewPlugin (MonoPlugin::xmlTypeName, {}))
            master.insertPlugin (mono, -1, nullptr);
}

void EditBinder::rebuild (const Project& project, const AssetResolver& resolve)
{
    keepBeforeRebuild();
    const auto settings = project.settings();
    applySettings (edit, settings);
    {
        // The master's inserts, by the slot applySettings marked.
        static const juce::Identifier slotId ("blSlot");
        masterInserts.assign (settings.master_inserts.size(), nullptr);
        for (auto p : edit.getMasterPluginList().getPlugins())
            if (p->state.hasProperty (slotId))
            {
                const int slot = p->state[slotId];
                if (slot >= 0 && (size_t) slot < masterInserts.size())
                    masterInserts[(size_t) slot] = p;
                if (slot >= 0 && (size_t) slot < settings.master_inserts.size() && isKept (settings.master_inserts[(size_t) slot]))
                    keepPlugin (p, settings.master_inserts[(size_t) slot], "master", slot,
                                "master/" + slotKey (settings.master_inserts, (size_t) slot));
            }
    }

    // Remove the tracks we own (audio and folder tracks); keep Tracktion's
    // global tracks (tempo, markers, chords, arranger, master).
    for (auto t : te::getTopLevelTracks (edit))
        if (dynamic_cast<te::AudioTrack*> (t) != nullptr || dynamic_cast<te::FolderTrack*> (t) != nullptr)
            edit.deleteTrack (t);

    tracks.clear();

    auto nodes = project.nodes();
    const size_t count = nodes.size();
    tracks.assign (count, nullptr);
    inserts.assign (count, {});
    instruments.assign (count, nullptr);
    nodeIds.clear();
    for (const auto& n : nodes)
        nodeIds.push_back (juce::String (std::string (n.id)));

    auto kindOf = [&] (int i) { return std::string (nodes[(size_t) i].kind); };

    // Where each node sits in the engine. Tracktion plays a track inside a
    // submix folder into that folder only, and lets only top-level tracks
    // output into another audio track. So the engine tree follows the sound,
    // not the screen: a node routed to a summing stack goes inside that
    // folder; a node routed to an aux bus goes to the top level and outputs
    // into it. (The model refuses routes that loop.)
    std::vector<int> engineParent (count, -1);
    for (size_t i = 0; i < count; ++i)
    {
        const auto& n = nodes[i];
        if (n.output >= 0 && (size_t) n.output < count && n.output != (int) i)
            engineParent[i] = kindOf (n.output) == "summing_stack" ? n.output : -1;
        else
            engineParent[i] = n.parent;
    }

    // Place nodes once their engine parent exists; siblings keep song order.
    std::map<int, te::Track*> lastChild;
    std::vector<bool> placed (count, false);
    for (size_t pass = 0, done = 0; done < count && pass <= count; ++pass)
    {
        for (size_t i = 0; i < count; ++i)
        {
            const int p = engineParent[i];
            if (placed[i] || (p >= 0 && ! placed[(size_t) p]))
                continue;

            const auto& n = nodes[i];
            const auto kind = kindOf ((int) i);
            te::Track* parent = p >= 0 ? tracks[(size_t) p].get() : nullptr;
            te::Track* preceding = nullptr;
            if (auto it = lastChild.find (p); it != lastChild.end())
                preceding = it->second;
            else if (parent == nullptr)
                preceding = te::getTopLevelTracks (edit).getLast(); // after Tracktion's global tracks

            te::TrackInsertPoint ip (parent, preceding);
            te::Track::Ptr track;
            if (kind == "summing_stack")
                track = edit.insertNewFolderTrack (ip, nullptr, true);
            else if (kind == "folder_stack" || kind == "vca_track")
                track = edit.insertNewFolderTrack (ip, nullptr, false);
            else
                track = edit.insertNewAudioTrack (ip, nullptr, true);

            jassert (track != nullptr);
            track->setName (juce::String (std::string (n.name)));

            // An off track is built empty and silent: no plugins (§2m).
            if (auto vp = n.active ? volumePluginFor (*track) : nullptr)
            {
                vp->setVolumeDb ((float) n.fader_db);
                vp->setPan ((float) n.pan);
                // Inserts before the fader, in order, then mono, so the pan
                // knob places the mono sound. Plain folders carry no audio of
                // their own and get none. (Left out if this engine never
                // registered Backline's plugins.)
                if (auto* list = kind == "folder_stack" || kind == "vca_track" ? nullptr : pluginListFor (*track))
                    for (const auto& ins : n.inserts)
                    {
                        auto made = makeInsert (edit, ins);
                        if (made != nullptr)
                        {
                            // Backline's own plugins gain-match inside; any
                            // other gets a tap before it and a trim after it.
                            auto shared = ins.host != 0 && (ins.gain_match || ins.delta)
                                              ? std::make_shared<MatchShared>() : nullptr;
                            auto addMatch = [&] (MatchPlugin::Role role)
                            {
                                if (shared == nullptr)
                                    return;
                                shared->gainMatch = ins.gain_match;
                                shared->delta = ins.delta;
                                if (auto m = edit.getPluginCache().createNewPlugin (MatchPlugin::xmlTypeName, {}))
                                    if (auto* mp = dynamic_cast<MatchPlugin*> (m.get()))
                                    {
                                        mp->setup (role, shared);
                                        list->insertPlugin (m, list->indexOf (vp), nullptr);
                                        // Bypassed, the trim goes too: bypass compares with the dry sound.
                                        m->setEnabled (! ins.bypass);
                                    }
                            };
                            addMatch (MatchPlugin::Role::tap);
                            list->insertPlugin (made, list->indexOf (vp), nullptr);
                            made->setEnabled (! ins.bypass);
                            addMatch (MatchPlugin::Role::trim);
                            if (isKept (ins))
                            {
                                const auto slot = inserts[i].size();
                                keepPlugin (made, ins, nodeIds[i], (int) slot,
                                            nodeIds[i] + "/" + slotKey (n.inserts, slot));
                            }
                        }
                        inserts[i].push_back (made);
                    }
                // The instrument goes first, so the track's MIDI reaches it
                // and its sound runs through the inserts.
                if (kind == "instrument_track" && ! n.instrument.empty())
                    if (auto* list = pluginListFor (*track))
                        if (auto made = makeInstrument (edit, n))
                        {
                            list->insertPlugin (made, 0, nullptr);
                            made->setEnabled (! n.instrument[0].bypass);
                            instruments[i] = made;
                            if (n.instrument[0].host == 2)
                                if (auto fx = makeMidiFx (edit, n))
                                    list->insertPlugin (fx, 0, nullptr); // in front of it
                            if (isKept (n.instrument[0]))
                                keepPlugin (made, n.instrument[0], nodeIds[i], -1, nodeIds[i] + "/inst");
                        }
                if (n.mono)
                    if (auto* list = pluginListFor (*track))
                        if (auto mono = edit.getPluginCache().createNewPlugin (MonoPlugin::xmlTypeName, {}))
                            list->insertPlugin (mono, list->indexOf (vp), nullptr);
            }
            const bool silent = n.mute || ! n.active;
            if (auto at = dynamic_cast<te::AudioTrack*> (track.get()))  { at->setMute (silent); at->setSolo (n.solo && n.active); }
            if (auto ft = dynamic_cast<te::FolderTrack*> (track.get())) { ft->setMute (silent); ft->setSolo (n.solo && n.active); }

            lastChild[p] = track.get();
            tracks[i] = track;
            placed[i] = true;
            ++done;
        }
    }

    // Outputs into aux busses.
    for (size_t i = 0; i < count; ++i)
    {
        const int o = nodes[i].output;
        if (o < 0 || (size_t) o >= count || tracks[i] == nullptr)
            continue;
        if (auto bus = dynamic_cast<te::AudioTrack*> (tracks[(size_t) o].get()))
            if (auto* out = te::getTrackOutput (*tracks[i]))
                out->setOutputToTrack (bus);
    }

    applyLowLatency (nodes, settings);

    // Sidechains: a compressor or gate keyed from another track. Tracktion
    // sends the source's sound on a bus of its own into the plugin's inputs
    // 3 and 4. (The model refuses sources that would loop.)
    for (size_t i = 0; i < count; ++i)
        for (size_t s = 0; s < nodes[i].inserts.size() && i < inserts.size() && s < inserts[i].size(); ++s)
        {
            const auto source = toJuce (nodes[i].inserts[s].sidechain);
            auto* d = dynamic_cast<DspPlugin*> (inserts[i][s].get());
            if (source.isEmpty() || d == nullptr || ! d->isKeyable())
                continue;
            for (size_t k = 0; k < count && k < nodeIds.size(); ++k)
                if (k != i && nodeIds[k] == source && tracks[k] != nullptr)
                {
                    d->setSidechainSourceID (tracks[k]->itemID);
                    d->guessSidechainRouting();
                    break;
                }
        }

    // Sends: an aux return on each bus that's sent to, an aux send on each
    // sender, before the fader (pre) or after it (post).
    std::map<int, int> busNumbers;
    for (size_t i = 0; i < count; ++i)
        for (const auto& snd : nodes[i].sends)
            if (snd.to >= 0 && (size_t) snd.to < count && ! busNumbers.count (snd.to) && busNumbers.size() < maxAuxBusses)
                busNumbers.emplace (snd.to, (int) busNumbers.size());

    for (auto [node, bus] : busNumbers)
        if (auto* list = pluginListFor (*tracks[(size_t) node]))
            if (auto ret = edit.getPluginCache().createNewPlugin (te::AuxReturnPlugin::xmlTypeName, {}))
            {
                ret->state.setProperty (te::IDs::busNum, bus, nullptr);
                list->insertPlugin (ret, 0, nullptr);
            }

    for (size_t i = 0; i < count; ++i)
    {
        auto* list = tracks[i] != nullptr && nodes[i].active ? pluginListFor (*tracks[i]) : nullptr;
        if (list == nullptr)
            continue;
        for (const auto& snd : nodes[i].sends)
        {
            auto bus = busNumbers.find (snd.to);
            if (bus == busNumbers.end())
                continue;
            auto p = edit.getPluginCache().createNewPlugin (te::AuxSendPlugin::xmlTypeName, {});
            auto send = dynamic_cast<te::AuxSendPlugin*> (p.get());
            if (send == nullptr)
                continue;
            send->state.setProperty (te::IDs::busNum, bus->second, nullptr);
            send->setGainDb ((float) snd.level_db);
            const int fader = volumePluginFor (*tracks[i]) != nullptr ? list->indexOf (volumePluginFor (*tracks[i])) : -1;
            const int at = fader < 0 ? -1 : (snd.pre ? fader : fader + 1);
            list->insertPlugin (p, at, nullptr);
        }
    }

    // Smart meters: one tap on every track and the master: last (after the
    // fader) or, when the track asks, just before its volume plugin.
    meters = std::make_shared<MeterTap> ((uint32_t) count + 1);
    auto addMeter = [&] (te::PluginList& list, uint32_t slot, bool truePeak, int at = -1)
    {
        if (auto p = edit.getPluginCache().createNewPlugin (MeterPlugin::xmlTypeName, {}))
            if (auto m = dynamic_cast<MeterPlugin*> (p.get()))
            {
                m->setTap (meters, slot, truePeak);
                list.insertPlugin (p, at, nullptr);
            }
    };
    for (size_t i = 0; i < count; ++i)
    {
        // A plain folder carries no audio of its own, and Tracktion would
        // treat a folder with any plugin as a summing one: no tap there.
        auto ft = dynamic_cast<te::FolderTrack*> (tracks[i].get());
        if (tracks[i] == nullptr || ! nodes[i].active || (ft != nullptr && ! ft->isSubmixFolder()))
            continue;
        if (auto* list = pluginListFor (*tracks[i]))
        {
            int at = -1;
            if (nodes[i].meter_pre)
                if (auto* vp = volumePluginFor (*tracks[i]))
                    at = list->indexOf (vp);
            addMeter (*list, (uint32_t) i, false, at);
        }
    }
    auto& master = edit.getMasterPluginList();
    for (auto p : master.getPlugins())
        if (dynamic_cast<MeterPlugin*> (p) != nullptr || dynamic_cast<PreviewPlugin*> (p) != nullptr)
            p->deleteFromParent();
    addMeter (master, (uint32_t) count, true); // the master always shows true peak

    // The browser's preview, after the meter: heard, never measured.
    {
        preview->deck->set_song (bpmOf (edit), quartersPerBarOf (edit));
        if (auto p = edit.getPluginCache().createNewPlugin (PreviewPlugin::xmlTypeName, {}))
            if (auto* pre = dynamic_cast<PreviewPlugin*> (p.get()))
            {
                pre->setDeck (preview);
                master.insertPlugin (p, -1, nullptr);
            }
    }

    // Clips: positions are in project samples.
    numClips = 0;
    if (! resolve)
        return;

    const double rate = (double) project.sample_rate();
    std::map<juce::String, juce::File> files;
    for (const auto& c : project.clips())
    {
        auto at = dynamic_cast<te::AudioTrack*> (trackForNode (c.node));
        if (at == nullptr)
            continue;
        if (c.node < nodes.size() && std::string (nodes[c.node].kind) == "instrument_track")
        {
            placeMidiClip (*at, c, rate);
            continue;
        }

        const auto id = toJuce (c.asset);
        auto it = files.find (id);
        if (it == files.end())
            it = files.emplace (id, resolve (id)).first;
        if (! it->second.existsAsFile())
            continue;

        te::ClipPosition pos { { te::TimePosition::fromSeconds ((double) c.start / rate),
                                 te::TimeDuration::fromSeconds ((double) c.length / rate) },
                               te::TimeDuration::fromSeconds ((double) c.offset / rate) };
        if (auto clip = at->insertWaveClip (it->second.getFileNameWithoutExtension(), it->second, pos, false))
        {
            // Looped: the reader goes round inside the clip, with no join.
            if (c.loop_length > 0)
                clip->setLoopRange ({ te::TimePosition::fromSeconds ((double) c.loop_start / rate),
                                      te::TimeDuration::fromSeconds ((double) c.loop_length / rate) });
            clip->setGainDB ((float) c.gain_db);
            // Fades: the same four curves the model draws and tests (bl-model clips.rs).
            clip->setFadeInType (fadeCurve (c.fade_in_shape));
            clip->setFadeOutType (fadeCurve (c.fade_out_shape));
            clip->setFadeIn (te::TimeDuration::fromSeconds ((double) std::max<int64_t> (0, c.fade_in) / rate));
            clip->setFadeOut (te::TimeDuration::fromSeconds ((double) std::max<int64_t> (0, c.fade_out) / rate));
            // Its gain line, when it has one: a plugin of its own.
            if (! c.gain_line.empty())
                if (auto p = edit.getPluginCache().createNewPlugin (ClipGainPlugin::xmlTypeName, {}))
                    if (auto* g = dynamic_cast<ClipGainPlugin*> (p.get()))
                        if (auto* list = clip->getPluginList())
                        {
                            g->setLine (std::vector<float> (c.gain_line.begin(), c.gain_line.end()),
                                        c.gain_line_step, c.gain_line_origin, rate);
                            list->insertPlugin (p, -1, nullptr);
                        }
            ++numClips;
        }
    }
}

void EditBinder::placeMidiClip (te::AudioTrack& track, const BridgeClip& c, double rate)
{
    const te::TimeRange range { te::TimePosition::fromSeconds ((double) c.start / rate),
                                te::TimeDuration::fromSeconds ((double) c.length / rate) };
    auto clip = track.insertMIDIClip (range, nullptr);
    if (clip == nullptr)
        return;
    // Notes count from the clip's content origin (start less offset), as
    // the model keeps them, so trims and splits move the window only.
    clip->setOffset (te::TimeDuration::fromSeconds ((double) std::max<int64_t> (0, c.offset) / rate));
    auto& seq = clip->getSequence();
    for (const auto& n : c.notes)
        seq.addNote ((int) n.pitch, te::BeatPosition::fromBeats (n.start_beats),
                     te::BeatDuration::fromBeats (n.length_beats), (int) n.velocity, 0, nullptr);
    ++numClips;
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
    if (meters == nullptr || index >= tracks.size())
        return meter_bank_new (0)->reading (0);
    return meters->bank->reading ((uint32_t) index);
}

MeterReading EditBinder::masterMeter() const
{
    return meters != nullptr ? meters->bank->reading ((uint32_t) tracks.size()) : meter_bank_new (0)->reading (0);
}

float EditBinder::reductionFor (size_t index, size_t slot) const
{
    if (index >= inserts.size() || slot >= inserts[index].size())
        return 0.0f;
    if (auto* d = dynamic_cast<DspPlugin*> (inserts[index][slot].get()))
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
        return modulationOf (index < instruments.size() ? instruments[index].get() : nullptr, settings);
    if (index >= inserts.size() || (size_t) slot >= inserts[index].size())
        return modulationOf (nullptr, settings);
    return modulationOf (inserts[index][(size_t) slot].get(), settings);
}

std::vector<float> EditBinder::masterModulationFor (size_t slot, size_t settings) const
{
    return modulationOf (slot < masterInserts.size() ? masterInserts[slot].get() : nullptr, settings);
}

void EditBinder::applyLowLatency (const rust::Vec<BridgeNode>& nodes, const BridgeSettings& settings)
{
    lowLatencyReport = {};
    if (! lowLatency)
        return;
    const auto count = nodes.size();
    // Monitored: the armed tracks and every stack above them; all when none is armed.
    std::vector<bool> watched (count, false);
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

    auto latencyOf = [] (const te::Plugin::Ptr& p) { return p != nullptr && p->isEnabled() ? p->getLatencySeconds() : 0.0; };
    auto masterLatency = [&]
    {
        double sum = 0;
        for (auto& p : masterInserts)
            sum += latencyOf (p);
        return sum;
    };
    // The longest monitoring path: a watched track, its stacks, the master.
    auto longest = [&]
    {
        double worst = 0;
        for (size_t i = 0; i < count && i < inserts.size(); ++i)
        {
            if (! watched[i] || nodes[i].kind == "folder_stack" || nodes[i].kind == "summing_stack")
                continue;
            double path = 0;
            for (int k = (int) i, guard = 0; k >= 0 && (size_t) k < count && guard < 64; k = nodes[(size_t) k].parent, ++guard)
                if ((size_t) k < inserts.size())
                    for (auto& p : inserts[(size_t) k])
                        path += latencyOf (p);
            worst = std::max (worst, path);
        }
        return 1000.0 * (worst + masterLatency());
    };
    lowLatencyReport.beforeMs = longest();
    auto bypass = [&] (te::Plugin::Ptr& p, const juce::String& where)
    {
        if (latencyOf (p) > 0.0)
        {
            p->setEnabled (false);
            if (lowLatencyReport.changed.size() < 256)
                lowLatencyReport.changed.add (where + ": " + p->getName());
        }
    };
    for (size_t i = 0; i < count && i < inserts.size(); ++i)
        if (watched[i])
            for (auto& p : inserts[i])
                bypass (p, toJuce (nodes[i].name));
    for (auto& p : masterInserts)
        bypass (p, "Master");
    lowLatencyReport.afterMs = longest();
    juce::ignoreUnused (settings);
}

bool EditBinder::renderFreeze (size_t index, const juce::File& out, double rate, juce::String& error)
{
    auto* at = index < tracks.size() ? dynamic_cast<te::AudioTrack*> (tracks[index].get()) : nullptr;
    if (at == nullptr)
    {
        error = "only tracks with clips freeze";
        return false;
    }
    if (rate < 8000.0 || rate > 768000.0)
    {
        error = "that sample rate can't be rendered";
        return false;
    }
    // Stop, and let go of the audio device until the render is done: the
    // device and the render must never run the same plugins at once.
    te::TransportControl::stopAllTransports (edit.engine, false, true);
    const te::Edit::ScopedRenderStatus offTheDevice (edit, true);
    // Before the fader: unity, centred; out to the main mix, not a bus.
    if (auto* vp = volumePluginFor (*at))
    {
        vp->setVolumeDb (0.0f);
        vp->setPan (0.0f);
    }
    if (auto* o = te::getTrackOutput (*at))
        o->setOutputToDefaultDevice (false);
    te::Track::Array only;
    only.add (at);
    juce::Array<te::Track*> onlyList { at };
    // As Tracktion's own freeze: this track is heard whatever its mute or
    // anyone's solo, and nothing else is.
    const te::FreezePointPlugin::ScopedTrackSoloIsolator isolator (edit, only);
    te::Renderer::Parameters r (edit);
    r.destFile = out;
    r.audioFormat = edit.engine.getAudioFileFormatManager().getWavFormat();
    r.bitDepth = 32;
    r.sampleRateForAudio = rate;
    r.blockSizeForAudio = 512;
    // The song and a tail for reverbs and delays.
    r.time = { te::TimePosition(), edit.getLength() + te::TimeDuration::fromSeconds (3.0) };
    r.tracksToDo = te::toBitSet (onlyList);
    r.usePlugins = true;
    r.useMasterPlugins = false;
    r.canRenderInMono = false;
    out.deleteFile();
    // Run here, start to end (no progress window).
    auto task = te::render_utils::createRenderTask (r, "Freeze", nullptr, nullptr);
    if (task == nullptr)
    {
        error = "there's nothing to render";
        return false;
    }
    while (task->runJob() == juce::ThreadPoolJob::jobNeedsRunningAgain)
    {}
    if (task->errorMessage.isNotEmpty() || ! out.existsAsFile() || out.getSize() <= 44)
    {
        error = task->errorMessage.isNotEmpty() ? task->errorMessage : juce::String ("the render didn't make a file");
        out.deleteFile();
        return false;
    }
    return true;
}

tracktion::Plugin* EditBinder::insertPlugin (size_t index, size_t slot) const
{
    return index < inserts.size() && slot < inserts[index].size() ? inserts[index][slot].get() : nullptr;
}

float EditBinder::masterReductionFor (size_t slot) const
{
    if (slot < masterInserts.size())
        if (auto* d = dynamic_cast<DspPlugin*> (masterInserts[slot].get()))
            return d->getReductionDb();
    return 0.0f;
}

te::Track* EditBinder::trackForNodeId (const juce::String& nodeId) const
{
    for (size_t i = 0; i < nodeIds.size() && i < tracks.size(); ++i)
        if (nodeIds[i] == nodeId)
            return tracks[i].get();
    return nullptr;
}

//==============================================================================
/** A slot's key for keeping state across rebuilds (ADR-0006): the
    insert's own id, which it keeps as it moves; in songs from before ids,
    its kind and which of that kind it is on the strip. */
static juce::String slotKey (const rust::Vec<BridgeInsert>& list, size_t slot)
{
    const auto uid = std::string (list[slot].uid);
    const auto kind = std::string (list[slot].kind);
    int nth = 0;
    for (size_t k = 0; k < slot; ++k)
        nth += (uid.empty() ? std::string (list[k].kind) == kind : std::string (list[k].uid) == uid) ? 1 : 0;
    return (uid.empty() ? "kind:" + juce::String (kind) : "uid:" + juce::String (uid)) + "#" + juce::String (nth);
}

void EditBinder::keepBeforeRebuild()
{
    kept.clear();
    for (auto& k : keptSlots)
        if (k.plugin != nullptr)
        {
            k.plugin->flushPluginStateToValueTree();
            Kept s;
            s.tree = k.plugin->state.createCopy();
            s.windowOpen = k.plugin->windowState != nullptr && k.plugin->windowState->isWindowShowing();
            s.hash = k.hash;
            kept[k.key] = s;
        }
    keptSlots.clear();
}

/** A state tree fits a plugin when it's the same type of plugin. */
static bool fits (const juce::ValueTree& tree, const te::Plugin& p)
{
    return tree.isValid() && tree.hasType (p.state.getType())
        && tree[te::IDs::type].toString() == p.state[te::IDs::type].toString();
}

void EditBinder::keepPlugin (te::Plugin::Ptr p, const BridgeInsert& ins, const juce::String& nodeId, int slot, const juce::String& key)
{
    if (p == nullptr)
        return;
    bool reopen = false;
    juce::String known;
    const auto hash = juce::String (std::string (ins.state));
    auto it = kept.find (key);
    if (it != kept.end())
        reopen = it->second.windowOpen;
    // Memory wins unless the song brings a different state (a Version
    // restored, a collaborator's save).
    if (it != kept.end() && (hash.isEmpty() || hash == it->second.hash))
    {
        if (fits (it->second.tree, *p))
            p->restorePluginStateFromValueTree (it->second.tree);
        known = it->second.hash;
    }
    else if (hash.isNotEmpty() && stateLoader)
    {
        known = hash;
        const auto bytes = stateLoader (hash);
        const auto tree = bytes.isEmpty() ? juce::ValueTree() : juce::ValueTree::readFromData (bytes.getData(), bytes.getSize());
        if (fits (tree, *p))
            p->restorePluginStateFromValueTree (tree);
        else if (bytes.getSize() > 0)
            log_warn (("a kept plugin state doesn't fit " + p->getName() + "; it opens at its defaults").toStdString());
    }
    keptSlots.push_back ({ key, nodeId, slot, p, known });
    if (reopen)
        p->showWindowExplicitly();
}

std::vector<EditBinder::PluginState> EditBinder::collectPluginStates()
{
    std::vector<PluginState> out;
    for (auto& k : keptSlots)
        if (k.plugin != nullptr)
        {
            k.plugin->flushPluginStateToValueTree();
            juce::MemoryOutputStream mo;
            k.plugin->state.writeToStream (mo);
            out.push_back ({ k.nodeId, k.slot, mo.getMemoryBlock() });
        }
    return out;
}

void EditBinder::noteKeptHash (const juce::String& nodeId, int slot, const juce::String& hash)
{
    for (auto& k : keptSlots)
        if (k.nodeId == nodeId && k.slot == slot)
            k.hash = hash;
}

te::Plugin* EditBinder::keptPlugin (const juce::String& nodeId, int slot) const
{
    for (const auto& k : keptSlots)
        if (k.nodeId == nodeId && k.slot == slot)
            return k.plugin.get();
    return nullptr;
}

bool EditBinder::openPluginWindow (const juce::String& nodeId, int slot)
{
    if (auto* p = keptPlugin (nodeId, slot))
    {
        p->showWindowExplicitly();
        return true;
    }
    return false;
}

bool EditBinder::playLive (const juce::String& nodeId, int pitch, int velocity)
{
    for (size_t i = 0; i < instruments.size() && i < nodeIds.size(); ++i)
        if (nodeIds[i] == nodeId)
        {
            if (auto* p = dynamic_cast<InstrumentPlugin*> (instruments[i].get()))
                return p->playLive (pitch, velocity);
            // An installed instrument hears the track's live MIDI.
            if (instruments[i] != nullptr && pitch >= 0 && pitch < 128)
                if (auto* t = dynamic_cast<te::AudioTrack*> (tracks[i].get()))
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
    if (meters != nullptr)
        meters->bank->reset_all();
}

te::Track* EditBinder::trackForNode (size_t index) const
{
    return index < tracks.size() ? tracks[index].get() : nullptr;
}

// Fixed decimals with no "-0.0": float round trips differ slightly by platform.
static juce::String fixed (double v, int decimals)
{
    const double scale = std::pow (10.0, decimals);
    double r = std::round (v * scale) / scale;
    if (r == 0.0) r = 0.0; // turns -0.0 into 0.0
    return juce::String (r, decimals);
}

static void describeTrack (te::Track& t, int depth, juce::String& out)
{
    juce::String kind;
    bool muted = false, solo = false;

    if (auto ft = dynamic_cast<te::FolderTrack*> (&t))
    {
        kind = ft->isSubmixFolder() ? "submix" : "folder";
        muted = ft->isMuted (false);
        solo = ft->isSolo (false);
    }
    else if (auto at = dynamic_cast<te::AudioTrack*> (&t))
    {
        kind = "audio";
        muted = at->isMuted (false);
        solo = at->isSolo (false);
    }
    else
    {
        return; // global tracks are not part of the scope tree
    }

    out << juce::String::repeatedString ("  ", depth) << kind << " \"" << t.getName() << "\"";

    if (auto vp = volumePluginFor (t))
        out << " vol=" << fixed (vp->getVolumeDb(), 1) << "dB pan=" << fixed (vp->getPan(), 2);

    if (muted) out << " M";
    if (solo)  out << " S";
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
                chain << " " << d->getKind() << (d->isEnabled() ? "" : "(bypassed)");
                shown = true;
            }
            else if (dynamic_cast<te::VolumeAndPanPlugin*> (p) != nullptr)
            {
                chain << " |fader|";
            }
        }
        if (shown)
            out << chain;
    }
    out << "\n";

    if (auto at = dynamic_cast<te::AudioTrack*> (&t))
        for (auto c : at->getClips())
            out << juce::String::repeatedString ("  ", depth + 1) << "clip \"" << c->getName() << "\" at="
                << fixed (c->getPosition().getStart().inSeconds(), 3) << "s len="
                << fixed (c->getPosition().getLength().inSeconds(), 3) << "s\n";

    for (auto child : t.getAllSubTracks (false))
        describeTrack (*child, depth + 1, out);
}

juce::String EditBinder::describe (te::Edit& edit)
{
    juce::String out;
    auto* tempo = edit.tempoSequence.getTempo (0);
    auto* sig = edit.tempoSequence.getTimeSig (0);
    out << "song " << (tempo != nullptr ? juce::String (tempo->getBpm(), 1) : "?") << " BPM "
        << (sig != nullptr ? juce::String (sig->numerator.get()) + "/" + juce::String (sig->denominator.get()) : "?")
        << ", click " << (! edit.clickTrackEnabled ? "off" : edit.clickTrackRecordingOnly ? "recording" : "always")
        << ", count-in " << edit.getNumCountInBeats() << " beats\n";
    for (auto p : edit.getMasterPluginList().getPlugins())
        if (dynamic_cast<MonoPlugin*> (p) != nullptr)
            out << "master mono\n";
    for (auto t : te::getTopLevelTracks (edit))
        describeTrack (*t, 0, out);
    return out;
}

} // namespace bl
