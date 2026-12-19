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
    g.setColour (Theme::colour (color::brass));
    g.drawText ("BACKLINE", bar.removeFromLeft (160), juce::Justification::centredLeft);

    g.setFont (Theme::ui (Theme::size (3), true));
    g.setColour (Theme::colour (color::text));
    g.drawText (toJuce (project->title()), bar.removeFromLeft (300), juce::Justification::centredLeft);

    g.setFont (Theme::value (Theme::size (1)));
    g.setColour (Theme::colour (color::muted));
    auto info = juce::String (project->tempo_bpm(), 0) + " BPM  ·  " + juce::String ((int) project->sample_rate()) + " Hz  ·  "
              + juce::String ((int) binder.getNumBoundTracks()) + " tracks  ·  Ctrl+Alt+D diagnostics";
    g.drawText (info, bar, juce::Justification::centredRight);
}

void MainComponent::resized()
{
    auto r = getLocalBounds();
    r.removeFromTop (topBarHeight);
    if (diagnostics.isVisible())
        diagnostics.setBounds (r.removeFromBottom (260));
    arrangeViewport.setBounds (r);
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

void MainComponent::setDiagnosticsVisible (bool v)
{
    diagnostics.setVisible (v);
    if (v) diagnostics.refresh();
    resized();
}

bool MainComponent::keyPressed (const juce::KeyPress& k)
{
    const auto cmd = juce::ModifierKeys::commandModifier;
    auto fire = [] (const std::function<void()>& f) { if (f) f(); return true; };
    if (k == juce::KeyPress ('n', cmd, 0)) return fire (onNew);
    if (k == juce::KeyPress ('o', cmd, 0)) return fire (onOpen);
    if (k == juce::KeyPress ('s', cmd, 0)) return fire (onSave);

    if (k == juce::KeyPress ('d', juce::ModifierKeys::commandModifier | juce::ModifierKeys::altModifier, 0))
    {
        setDiagnosticsVisible (! diagnostics.isVisible());
        return true;
    }
    return false;
}

} // namespace bl
