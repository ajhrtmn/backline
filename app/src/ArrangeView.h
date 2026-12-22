// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineLookAndFeel.h"

namespace bl
{

/** M0 arrange view: the nested scope tree as track headers, with clips drawn
    on a timeline. Read-only for now; M2 replaces the timeline with the
    GPU-drawn edit window. */
class ArrangeView : public juce::Component
{
public:
    ArrangeView();

    /** Take a fresh copy of the project's rows and clips. */
    void setProject (const Project&);

    void paint (juce::Graphics&) override;
    void mouseDown (const juce::MouseEvent&) override;
    void mouseWheelMove (const juce::MouseEvent&, const juce::MouseWheelDetails&) override;

    /** Rows currently visible (collapsed stacks hide their children). */
    int getNumVisibleRows() const;
    int getNumRows() const { return (int) nodes.size(); }

    /** The node (index into Project::nodes()) whose lane is at `p`, or -1. */
    int nodeIndexAt (juce::Point<int> p) const;
    /** The project sample under x (clamped at 0). */
    int64_t sampleAtX (int x) const;
    /** The node's id, for passing back to the project. */
    juce::String nodeId (int index) const;
    bool nodeHoldsClips (int index) const;

    juce::StringArray getCollapsedNodeIds() const;
    void setCollapsedNodeIds (const juce::StringArray&);
    /** Clicked on the ruler: move the playhead here (seconds). */
    std::function<void (double)> onSeek;
    /** The arm button on a track header was clicked: node index, and the state wanted. */
    std::function<void (int, bool)> onArm;

    void setPlayheadSeconds (double);
    double getPlayheadSeconds() const noexcept { return playheadSeconds; }
    int xForSeconds (double) const;

    double getPixelsPerSecond() const noexcept { return pixelsPerSecond; }
    void setPixelsPerSecond (double);

    static constexpr int headerWidth = 260;
    static constexpr int rowHeight = 44;
    static constexpr int rulerHeight = 28;

private:
    std::vector<BridgeNode> nodes;
    std::vector<BridgeClip> clips;
    std::vector<bool> collapsed;
    juce::StringArray pendingCollapsed;
    double sampleRate = 48000.0;
    /** Where each bar starts, in seconds: the first hour. */
    std::vector<double> bars;
    double pixelsPerSecond = 40.0;
    double playheadSeconds = 0.0;

    bool isHidden (size_t index) const;
    std::vector<size_t> visibleRows() const;
    void paintRuler (juce::Graphics&, juce::Rectangle<int>);
    void paintHeader (juce::Graphics&, juce::Rectangle<int>, const BridgeNode&, size_t index);
    void paintLane (juce::Graphics&, juce::Rectangle<int>, size_t index);
};

} // namespace bl
