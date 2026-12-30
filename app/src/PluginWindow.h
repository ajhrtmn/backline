// An installed plugin's own window: in front of Backline's, never behind it.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "BacklineLookAndFeel.h"
#include "PluginCalls.h"

namespace te = tracktion;

namespace bl
{
class PluginWindow : public juce::DocumentWindow, private juce::FocusChangeListener
{
public:
    /** Null for a plugin that isn't loaded. One without a window of its own
        gets its settings as a list. */
    static std::unique_ptr<juce::Component> create (te::PluginWindowState& state)
    {
        auto* s = dynamic_cast<te::Plugin::WindowState*> (&state);
        auto* p = s != nullptr ? dynamic_cast<te::ExternalPlugin*> (&s->plugin) : nullptr;
        if (p == nullptr || p->getAudioPluginInstance() == nullptr)
            return {};
        std::unique_ptr<juce::Component> inside = p->createEditor();
        if (inside == nullptr)
            inside = std::make_unique<juce::GenericAudioProcessorEditor> (*p->getAudioPluginInstance());
        return std::unique_ptr<juce::Component> (new PluginWindow (*p, state, std::move (inside)));
    }

    ~PluginWindow() override
    {
        juce::Desktop::getInstance().removeFocusChangeListener (this);
        const InPlugin in (&plugin, Doing::window);
        clearContentComponent();
    }

    /** Which plugins have a window open, for whoever wonders who hangs. */
    static juce::StringArray open()
    {
        juce::StringArray all;
        for (int i = juce::TopLevelWindow::getNumTopLevelWindows(); --i >= 0;)
            if (auto* w = dynamic_cast<PluginWindow*> (juce::TopLevelWindow::getTopLevelWindow (i)))
                all.add (hostName (w->plugin.desc));
        return all;
    }

private:
    PluginWindow (te::ExternalPlugin& p, te::PluginWindowState& s, std::unique_ptr<juce::Component> inside)
        : DocumentWindow (p.getName(), Theme::colour (tokens::color::panel), DocumentWindow::closeButton), plugin (p), state (s)
    {
        setUsingNativeTitleBar (true);
        auto* editor = dynamic_cast<te::Plugin::EditorComponent*> (inside.get());
        setResizable (editor == nullptr || editor->allowWindowResizing(), false);
        setContentOwned (inside.release(), true);
        const auto at = state.choosePositionForPluginWindow();
        setTopLeftPosition (at);
        // A title bar that can be reached, whatever size it says it has.
        if (auto* d = juce::Desktop::getInstance().getDisplays().getDisplayForPoint (at))
            setTopLeftPosition (juce::jlimit (d->userArea.getX(), juce::jmax (d->userArea.getX(), d->userArea.getRight() - 120), at.x),
                                juce::jlimit (d->userArea.getY() + 30, juce::jmax (d->userArea.getY() + 30, d->userArea.getBottom() - 120), at.y));
        setAlwaysOnTop (true);
        juce::Desktop::getInstance().addFocusChangeListener (this);
    }

    void closeButtonPressed() override { state.closeWindowExplicitly(); }

    /** Over Backline, not over other programs. */
    void globalFocusChanged (juce::Component*) override
    {
       #if ! JUCE_LINUX // there it would take the window away and make it again
        if (const bool ours = juce::Process::isForegroundProcess(); ours != isAlwaysOnTop())
            setAlwaysOnTop (ours);
       #endif
    }

    te::ExternalPlugin& plugin;
    te::PluginWindowState& state;
};
} // namespace bl
