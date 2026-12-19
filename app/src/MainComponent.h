// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "ArrangeView.h"
#include "DiagnosticsPanel.h"
#include "EditBinder.h"

namespace bl
{

class MainComponent : public juce::Component,
                      public juce::FileDragAndDropTarget
{
public:
    MainComponent (tracktion::Engine&, Project&, EditBinder&);

    void paint (juce::Graphics&) override;
    void resized() override;
    bool keyPressed (const juce::KeyPress&) override;

    /** Show a different project (after New, Open or recovery). */
    void setProject (Project&);

    void setDiagnosticsVisible (bool);
    bool isDiagnosticsVisible() const { return diagnostics.isVisible(); }

    ArrangeView& getArrangeView() { return arrange; }
    DiagnosticsPanel& getDiagnostics() { return diagnostics; }

    /** File commands, wired up by the application. */
    std::function<void()> onNew, onOpen, onSave, onUndo, onRedo;

    /** Audio files dropped on a lane: node index (-1 = not a track lane) and
        the project sample under the drop point. */
    std::function<void (const juce::StringArray& files, int nodeIndex, int64_t startSample)> onFilesDropped;

    bool isInterestedInFileDrag (const juce::StringArray&) override;
    void filesDropped (const juce::StringArray&, int x, int y) override;

    static constexpr int topBarHeight = 48;

private:
    Project* project;
    EditBinder& binder;
    ArrangeView arrange;
    DiagnosticsPanel diagnostics;
    juce::Viewport arrangeViewport;
};

} // namespace bl
