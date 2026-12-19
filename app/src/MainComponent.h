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
    juce::Point<int> getScroll() const { return arrangeViewport.getViewPosition(); }
    void setScroll (juce::Point<int> p) { arrangeViewport.setViewPosition (p); }

    /** A thin bar under the top bar for notices like "New build ready". */
    void showNotice (const juce::String& text, const juce::String& buttonText, std::function<void()> onClick);
    void hideNotice();

    /** File commands, wired up by the application. */
    std::function<void()> onNew, onOpen, onSave, onUndo, onRedo, onRestart;
    std::function<void()> onPlayPause, onReturnToStart, onVersions, onDevNote;

    /** Show where the transport is (called about 30 times a second). */
    void setTransportInfo (double seconds, bool playing);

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
    double transportSeconds = -1.0;
    bool transportPlaying = false;
    juce::Rectangle<int> transportArea() const;
    juce::Label notice;
    juce::TextButton noticeButton;
    static constexpr int noticeHeight = 30;
};

} // namespace bl
