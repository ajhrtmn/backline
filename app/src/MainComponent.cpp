// SPDX-License-Identifier: GPL-3.0-or-later
#include "MainComponent.h"

namespace bl
{

using namespace tokens;

MainComponent::MainComponent (tracktion::Engine& engine, Project& p, EditBinder& b)
    : project (&p), binder (b), diagnostics (engine)
{
    arrange.setProject (*project);
    arrangeViewport.setViewedComponent (&arrange, false);
    arrangeViewport.setScrollBarsShown (true, true);
    addAndMakeVisible (arrangeViewport);
    addChildComponent (diagnostics);
    notice.setColour (juce::Label::backgroundColourId, Theme::colour (color::panel));
    notice.setColour (juce::Label::textColourId, Theme::colour (color::text));
    notice.setFont (Theme::ui (Theme::size (2), false));
    addChildComponent (notice);
    addChildComponent (noticeButton);
    addChildComponent (commandBar);
    commandBar.onClose = [this] { resized(); grabKeyboardFocus(); };
    addChildComponent (overlay);
    setWantsKeyboardFocus (true);
}

void MainComponent::paint (juce::Graphics& g)
{
    g.fillAll (Theme::colour (color::bg));

    auto bar = getLocalBounds().removeFromTop (topBarHeight);
    g.setColour (Theme::colour (color::panel));
    g.fillRect (bar);
    g.setColour (Theme::colour (color::line));
    g.fillRect (bar.removeFromBottom (1));

    bar.reduce (Theme::space (3), 0);
    g.setFont (Theme::display (Theme::size (5)));
    g.setColour (Theme::colour (color::accent));
    g.drawText ("BACKLINE", bar.removeFromLeft (160), juce::Justification::centredLeft);

    g.setFont (Theme::ui (Theme::size (3), true));
    g.setColour (Theme::colour (color::text));
    g.drawText (toJuce (project->title()), bar.removeFromLeft (300), juce::Justification::centredLeft);

    // Transport readout: state and time (m:ss.mmm)
    {
        auto t = juce::jmax (0.0, transportSeconds);
        auto mins = (int) (t / 60.0);
        auto secs = t - mins * 60.0;
        auto text = juce::String (transportPlaying ? juce::CharPointer_UTF8 ("\xe2\x96\xb6  ") : juce::CharPointer_UTF8 ("\xe2\x96\xa0  "))
                  + juce::String (mins) + ":" + juce::String (secs, 3).paddedLeft ('0', 6);
        auto area = transportArea();
        if (transportRecording)
        {
            // Recording shows as a filled dot, the word REC and red time (BL-ENC-01).
            auto rec = area.removeFromLeft (64);
            g.setColour (Theme::colour (color::clip));
            g.fillEllipse (rec.removeFromLeft (14).toFloat().withSizeKeepingCentre (12, 12));
            g.setFont (Theme::ui (Theme::size (2), true));
            g.drawText ("REC", rec.withTrimmedLeft (6), juce::Justification::centredLeft);
        }
        g.setFont (Theme::value (Theme::size (4)));
        g.setColour (Theme::colour (transportRecording ? color::clip : transportPlaying ? color::signal : color::text));
        g.drawText (text, area, juce::Justification::centredLeft);
    }

    g.setFont (Theme::value (Theme::size (1)));
    g.setColour (Theme::colour (color::muted));
    auto s = project->settings();
    static const char* clickNames[] = { "click off", "click rec", "click on" };
    auto info = juce::String (s.tempo_bpm, 0) + " BPM  ·  " + juce::String ((int) s.meter_beats) + "/" + juce::String ((int) s.meter_unit)
              + (s.key.empty() ? juce::String() : "  ·  " + toJuce (s.key))
              + "  ·  " + clickNames[juce::jlimit (0, 2, (int) s.click)] + "  ·  " + juce::String ((int) project->sample_rate()) + " Hz  ·  "
              + juce::String ((int) binder.getNumBoundTracks()) + " tracks  ·  Ctrl+K commands";
    g.drawText (info, bar, juce::Justification::centredRight);

    if (isStreamSafe())
    {
        auto b = streamBadgeArea().toFloat().reduced (0, 12);
        g.setColour (Theme::colour (color::signal));
        g.fillRoundedRectangle (b, radius::control);
        g.setColour (Theme::colour (color::bg));
        g.setFont (Theme::ui (Theme::size (0), true));
        g.drawText ("STREAM SAFE", b, juce::Justification::centred);
    }
}

juce::Rectangle<int> MainComponent::streamBadgeArea() const
{
    return { transportArea().getRight() + Theme::space (2), 0, 104, topBarHeight };
}

void MainComponent::openCommandBar()
{
    commandBar.open();
    resized();
}

void MainComponent::showAction (const juce::String& what, const juce::String& keys)
{
    if (overlayOn)
        overlay.add (what, keys);
}

void MainComponent::setActionOverlayVisible (bool v)
{
    overlayOn = v;
    overlay.setVisible (v);
    if (! v) overlay.clear();
    resized();
}

bool MainComponent::isStreamSafe() const { return stream_safe(); }

void MainComponent::setStreamSafe (bool on)
{
    set_stream_safe (on);
    if (diagnostics.isVisible()) diagnostics.refresh();
    repaint();
}

juce::Rectangle<int> MainComponent::transportArea() const
{
    return { 160 + 300 + Theme::space (3), 0, 264, topBarHeight };
}

void MainComponent::setTransportInfo (double seconds, bool playing, bool recording)
{
    if (seconds == transportSeconds && playing == transportPlaying && recording == transportRecording)
        return;
    transportSeconds = seconds;
    transportPlaying = playing;
    transportRecording = recording;
    repaint (transportArea());
    arrange.setPlayheadSeconds (seconds);
}

void MainComponent::resized()
{
    auto r = getLocalBounds();
    r.removeFromTop (topBarHeight);
    if (notice.isVisible())
    {
        auto bar = r.removeFromTop (noticeHeight);
        noticeButton.setBounds (bar.removeFromRight (220).reduced (4));
        notice.setBounds (bar);
    }
    if (commandBar.isVisible())
        commandBar.setBounds (r.removeFromTop (CommandBar::height));
    if (diagnostics.isVisible())
        diagnostics.setBounds (r.removeFromBottom (260));
    arrangeViewport.setBounds (r);
    overlay.setBounds (r.reduced (Theme::space (3)).removeFromBottom (ActionOverlay::maxLines * 30).removeFromLeft (720));
    overlay.toFront (false);
    arrange.setSize (juce::jmax (r.getWidth(), 2000),
                     juce::jmax (r.getHeight(), ArrangeView::rulerHeight + arrange.getNumRows() * ArrangeView::rowHeight));
}

void MainComponent::setProject (Project& p)
{
    project = &p;
    arrange.setProject (p);
    resized();
    repaint();
}

void MainComponent::showNotice (const juce::String& text, const juce::String& buttonText, std::function<void()> onClick)
{
    notice.setText (text, juce::dontSendNotification);
    noticeButton.setButtonText (buttonText);
    noticeButton.onClick = std::move (onClick);
    notice.setVisible (true);
    noticeButton.setVisible (true);
    resized();
}

void MainComponent::hideNotice()
{
    notice.setVisible (false);
    noticeButton.setVisible (false);
    resized();
}

void MainComponent::setDiagnosticsVisible (bool v)
{
    diagnostics.setVisible (v);
    if (v) diagnostics.refresh();
    resized();
}

bool MainComponent::isInterestedInFileDrag (const juce::StringArray& files)
{
    for (auto& f : files)
        if (juce::File (f).hasFileExtension ("wav;wave;bwf"))
            return true;
    return false;
}

void MainComponent::filesDropped (const juce::StringArray& files, int x, int y)
{
    juce::StringArray audio;
    for (auto& f : files)
        if (juce::File (f).hasFileExtension ("wav;wave;bwf"))
            audio.add (f);

    auto p = arrange.getLocalPoint (this, juce::Point<int> (x, y));
    if (onFilesDropped && ! audio.isEmpty())
        onFilesDropped (audio, arrange.nodeIndexAt (p), arrange.sampleAtX (p.x));
}

bool MainComponent::keyPressed (const juce::KeyPress& k)
{
    const auto cmd = juce::ModifierKeys::commandModifier;
    auto fire = [] (const std::function<void()>& f) { if (f) f(); return true; };
    if (k == juce::KeyPress ('n', cmd, 0)) return fire (onNew);
    if (k == juce::KeyPress ('o', cmd, 0)) return fire (onOpen);
    if (k == juce::KeyPress ('s', cmd, 0)) return fire (onSave);
    if (k == juce::KeyPress ('z', cmd, 0)) return fire (onUndo);
    if (k == juce::KeyPress ('z', cmd | juce::ModifierKeys::shiftModifier, 0)
        || k == juce::KeyPress ('y', cmd, 0)) return fire (onRedo);

    if (k == juce::KeyPress ('r', cmd | juce::ModifierKeys::altModifier, 0)) return fire (onRestart);
    if (k == juce::KeyPress ('n', cmd | juce::ModifierKeys::altModifier, 0)) return fire (onDevNote);
    if (k == juce::KeyPress ('v', cmd | juce::ModifierKeys::shiftModifier, 0)) return fire (onVersions);
    if (k == juce::KeyPress (juce::KeyPress::spaceKey)) return fire (onPlayPause);
    if (k == juce::KeyPress ('r', 0, 0) || k == juce::KeyPress ('R', 0, 0)) return fire (onRecord);
    if (k == juce::KeyPress (juce::KeyPress::returnKey) || k == juce::KeyPress (juce::KeyPress::homeKey)) return fire (onReturnToStart);

    if (k == juce::KeyPress ('k', cmd, 0)) { openCommandBar(); return true; }
    if (k == juce::KeyPress ('s', cmd | juce::ModifierKeys::altModifier, 0))
    {
        setStreamSafe (! isStreamSafe());
        if (onViewChanged) onViewChanged();
        return true;
    }

    if (k == juce::KeyPress ('d', juce::ModifierKeys::commandModifier | juce::ModifierKeys::altModifier, 0))
    {
        setDiagnosticsVisible (! diagnostics.isVisible());
        return true;
    }
    return false;
}

} // namespace bl
