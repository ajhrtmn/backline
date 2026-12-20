// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "ActionOverlay.h"
#include "ArrangeView.h"
#include "CommandBar.h"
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
    CommandBar& getCommandBar() { return commandBar; }
    ActionOverlay& getActionOverlay() { return overlay; }

    /** The command bar (Ctrl/Cmd+K). */
    void openCommandBar();

    /** Show an action on screen if the overlay is on (plan §2i). */
    void showAction (const juce::String& what, const juce::String& keys = {});
    void setActionOverlayVisible (bool);
    bool isActionOverlayVisible() const { return overlayOn; }

    /** Stream-safe mode: hides paths, names and emails everywhere on screen. */
    void setStreamSafe (bool);
    bool isStreamSafe() const;
    DiagnosticsPanel& getDiagnostics() { return diagnostics; }
    juce::Point<int> getScroll() const { return arrangeViewport.getViewPosition(); }
    void setScroll (juce::Point<int> p) { arrangeViewport.setViewPosition (p); }

    /** A thin bar under the top bar for notices like "New build ready". */
    void showNotice (const juce::String& text, const juce::String& buttonText, std::function<void()> onClick);
    void hideNotice();

    /** File commands, wired up by the application. */
    std::function<void()> onNew, onOpen, onSave, onUndo, onRedo, onRestart;
    std::function<void()> onPlayPause, onReturnToStart, onVersions, onDevNote, onRecord;
    /** Called when stream-safe mode or the overlay is toggled from the keyboard. */
    std::function<void()> onViewChanged;

    /** Show where the transport is (called about 30 times a second). */
    void setTransportInfo (double seconds, bool playing, bool recording = false);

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
    CommandBar commandBar;
    ActionOverlay overlay;
    bool overlayOn = false;
    juce::Rectangle<int> streamBadgeArea() const;
    juce::Viewport arrangeViewport;
    double transportSeconds = -1.0;
    bool transportPlaying = false;
    bool transportRecording = false;
    juce::Rectangle<int> transportArea() const;
    juce::Label notice;
    juce::TextButton noticeButton;
    static constexpr int noticeHeight = 30;
};

} // namespace bl
