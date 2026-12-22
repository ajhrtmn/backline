// SPDX-License-Identifier: GPL-3.0-or-later
#include "Recorder.h"

namespace te = tracktion;

namespace bl
{

Recorder::Recorder (te::Edit& e, EditBinder& b) : edit (e), binder (b)
{
    edit.getTransport().addListener (this);
}

Recorder::~Recorder()
{
    *alive = false;
    edit.getTransport().removeListener (this);
}

te::InputDeviceInstance* Recorder::firstAudioInput() const
{
    auto* ctx = edit.getCurrentPlaybackContext();
    if (ctx == nullptr)
        return nullptr;
    for (auto* in : ctx->getAllInputs())
        if (in->getInputDevice().getDeviceType() == te::InputDevice::waveDevice && in->getInputDevice().isEnabled())
            return in;
    return nullptr;
}

juce::String Recorder::whyNot (const Project& project) const
{
    if (! project.is_on_disk())
        return "Save the project first, so the takes have a folder to go in.";

    bool anyArmed = false;
    for (auto& n : project.nodes())
        anyArmed = anyArmed || n.armed;
    if (! anyArmed)
        return "Arm a track first (type: arm \"Lead Vox\").";

    if (edit.getCurrentPlaybackContext() != nullptr && firstAudioInput() == nullptr)
        return "There's no audio input to record from. Pick one in File > Audio Settings.";
    return {};
}

juce::String Recorder::start (const Project& project)
{
    if (auto why = whyNot (project); why.isNotEmpty())
        return why;

    edit.getTransport().ensureContextAllocated();
    auto* input = firstAudioInput();
    if (input == nullptr)
        return "There's no audio input to record from. Pick one in File > Audio Settings.";

    // Takes go into the project folder; add_recorded_take moves them on.
    auto folder = juce::File (toJuce (project.root_path())).getChildFile ("Project").getChildFile ("Recording");
    if (! folder.createDirectory())
        return "Couldn't make the recording folder " + toJuce (display_path (toRust (folder.getFullPathName()))) + ".";
    if (auto* wave = dynamic_cast<te::WaveInputDevice*> (&input->getInputDevice()))
        wave->setFilenameMask (folder.getFullPathName() + "/%track%");

    projectRate = (int64_t) project.sample_rate();
    nodeForTrack.clear();
    for (auto target : input->getTargets())
        (void) input->removeTarget (target, nullptr);

    auto nodes = project.nodes();
    for (size_t i = 0; i < nodes.size(); ++i)
    {
        if (! nodes[i].armed)
            continue;
        auto* track = binder.trackForNode (i);
        if (dynamic_cast<te::AudioTrack*> (track) == nullptr)
            continue;
        auto res = input->setTarget (track->itemID, false, nullptr);
        if (! res)
            return "Couldn't route the input to \"" + toJuce (nodes[i].name) + "\": " + res.error();
        input->setRecordingEnabled (track->itemID, true);
        nodeForTrack[track->itemID] = toJuce (nodes[i].id);
    }
    if (nodeForTrack.empty())
        return "Arm a track first (type: arm \"Lead Vox\").";

    auto now = juce::Time::getCurrentTime();
    startDate = now.formatted ("%Y-%m-%d");
    startTime = now.formatted ("%H:%M:%S");
    // Tracktion looks at the inputs again a moment after a track is given
    // one, and ends whatever they're recording then: a take of a few blocks,
    // while the transport goes on as if nothing happened. Its look is in the
    // message queue already, so this comes after it.
    starting = true;
    juce::MessageManager::callAsync ([weak = std::weak_ptr<bool> (alive), this]
    {
        if (auto a = weak.lock(); a && *a && std::exchange (starting, false))
            edit.getTransport().record (false);
    });
    return {};
}

void Recorder::stop()
{
    // Stopped during the count-in: nothing was played yet, so there's no
    // take (Tracktion would keep a scrap of the count-in at the start).
    if (std::exchange (starting, false))
        return;
    auto& t = edit.getTransport();
    auto* ctx = edit.getCurrentPlaybackContext();
    const bool countingIn = t.isRecording() && ctx != nullptr && ctx->isPlaybackGraphAllocated()
                         && ctx->getPosition() < t.getTimeWhenStarted();
    t.stop (countingIn, false);
}

bool Recorder::isRecording() const
{
    return starting || edit.getTransport().isRecording();
}

std::vector<juce::String> Recorder::getRecordingNodes() const
{
    std::vector<juce::String> out;
    if (isRecording())
        for (const auto& [track, node] : nodeForTrack)
            out.push_back (node);
    return out;
}

void Recorder::releaseInputs()
{
    auto* ctx = edit.getCurrentPlaybackContext();
    if (isRecording() || ctx == nullptr)
        return;
    for (auto* in : ctx->getAllInputs())
        if (in->getInputDevice().getDeviceType() == te::InputDevice::waveDevice)
            for (auto target : in->getTargets())
                (void) in->removeTarget (target, nullptr);
}

void Recorder::recordingStarted (te::SyncPoint, std::optional<te::TimeRange>)
{
    auto now = juce::Time::getCurrentTime();
    startDate = now.formatted ("%Y-%m-%d");
    startTime = now.formatted ("%H:%M:%S");
}

void Recorder::recordingFinished (te::InputDeviceInstance&, te::EditItemID target,
                                  const juce::ReferenceCountedArray<te::Clip>& clips)
{
    auto node = nodeForTrack.find (target);
    if (node == nodeForTrack.end())
        return;

    for (auto* c : clips)
        if (auto* wave = dynamic_cast<te::WaveAudioClip*> (c))
        {
            Take t;
            t.nodeId = node->second;
            t.file = wave->getSourceFileReference().getFile();
            t.startSample = (int64_t) std::llround (juce::jmax (0.0, wave->getPosition().getStart().inSeconds()) * (double) projectRate);
            t.date = startDate;
            t.time = startTime;
            finished.push_back (std::move (t));
        }
    if (finished.empty())
        return;

    // Hand over after Tracktion has finished with its clips: the application
    // rebinds, which replaces them with the project's own.
    juce::MessageManager::callAsync ([weak = std::weak_ptr<bool> (alive), this]
    {
        if (auto a = weak.lock(); a && *a)
            flush();
    });
}

void Recorder::flush()
{
    // Taken first: onTakes may come back here.
    if (auto takes = std::exchange (finished, {}); ! takes.empty() && onTakes)
        onTakes (std::move (takes));
}

} // namespace bl
