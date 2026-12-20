// SPDX-License-Identifier: GPL-3.0-or-later
#include "EditBinder.h"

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

static te::VolumeAndPanPlugin* volumePluginFor (te::Track& t)
{
    if (auto at = dynamic_cast<te::AudioTrack*> (&t))  return at->getVolumePlugin();
    if (auto ft = dynamic_cast<te::FolderTrack*> (&t)) return ft->getVolumePlugin();
    return nullptr;
}

/** Tempo, meter, metronome and count-in from the song (bl-model song.rs). */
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
    // Tracktion plays the click between -14 and 0 dB; quieter settings sound at -14 for now.
    edit.setClickTrackVolume (juce::Decibels::decibelsToGain ((float) s.click_level_db));
    edit.setCountInMode (s.count_in_bars == 0 ? te::Edit::CountIn::none
                       : s.count_in_bars == 1 ? te::Edit::CountIn::oneBar
                                              : te::Edit::CountIn::twoBar);
}

void EditBinder::rebuild (const Project& project, const AssetResolver& resolve)
{
    applySettings (edit, project.settings());

    // Remove the tracks we own (audio and folder tracks); keep Tracktion's
    // global tracks (tempo, markers, chords, arranger, master).
    for (auto t : te::getTopLevelTracks (edit))
        if (dynamic_cast<te::AudioTrack*> (t) != nullptr || dynamic_cast<te::FolderTrack*> (t) != nullptr)
            edit.deleteTrack (t);

    tracks.clear();

    auto nodes = project.nodes();
    tracks.reserve (nodes.size());

    // Last track inserted under each parent (-1 = top level), so siblings keep order.
    std::map<int, te::Track*> lastChild;

    for (size_t i = 0; i < nodes.size(); ++i)
    {
        const auto& n = nodes[i];
        auto kind = std::string (n.kind);

        te::Track* parent = n.parent >= 0 ? tracks[(size_t) n.parent].get() : nullptr;
        te::Track* preceding = nullptr;

        if (auto it = lastChild.find (n.parent); it != lastChild.end())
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

        if (auto vp = volumePluginFor (*track))
        {
            vp->setVolumeDb ((float) n.fader_db);
            vp->setPan ((float) n.pan);
        }

        if (auto at = dynamic_cast<te::AudioTrack*> (track.get()))  { at->setMute (n.mute); at->setSolo (n.solo); }
        if (auto ft = dynamic_cast<te::FolderTrack*> (track.get())) { ft->setMute (n.mute); ft->setSolo (n.solo); }

        lastChild[n.parent] = track.get();
        tracks.push_back (track);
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
            clip->setGainDB ((float) c.gain_db);
            // Fades: the same four curves the model draws and tests (bl-model clips.rs).
            clip->setFadeInType (fadeCurve (c.fade_in_shape));
            clip->setFadeOutType (fadeCurve (c.fade_out_shape));
            clip->setFadeIn (te::TimeDuration::fromSeconds ((double) std::max<int64_t> (0, c.fade_in) / rate));
            clip->setFadeOut (te::TimeDuration::fromSeconds ((double) std::max<int64_t> (0, c.fade_out) / rate));
            ++numClips;
        }
    }
}

te::AudioFadeCurve::Type EditBinder::fadeCurve (const rust::String& shape)
{
    const auto s = toJuce (shape);
    if (s == "linear")  return te::AudioFadeCurve::linear;
    if (s == "concave") return te::AudioFadeCurve::concave;
    if (s == "s-curve") return te::AudioFadeCurve::sCurve;
    return te::AudioFadeCurve::convex; // the model's default, and anything unknown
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
    for (auto t : te::getTopLevelTracks (edit))
        describeTrack (*t, 0, out);
    return out;
}

} // namespace bl
