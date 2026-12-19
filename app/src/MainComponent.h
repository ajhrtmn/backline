// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "ArrangeView.h"
#include "DiagnosticsPanel.h"
#include "EditBinder.h"

namespace bl
{

class MainComponent : public juce::Component
{
public:
    MainComponent (tracktion::Engine&, Project&, EditBinder&);

    void paint (juce::Graphics&) override;
    void resized() override;
    bool keyPressed (const juce::KeyPress&) override;

    void setDiagnosticsVisible (bool);
    bool isDiagnosticsVisible() const { return diagnostics.isVisible(); }

    ArrangeView& getArrangeView() { return arrange; }
    DiagnosticsPanel& getDiagnostics() { return diagnostics; }

    static constexpr int topBarHeight = 48;

private:
    Project& project;
    EditBinder& binder;
    ArrangeView arrange;
    DiagnosticsPanel diagnostics;
    juce::Viewport arrangeViewport;
};

} // namespace bl
