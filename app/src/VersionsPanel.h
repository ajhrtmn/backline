// Backline — the Versions window: save a named Version, see them all, restore one.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineLookAndFeel.h"

namespace bl
{

class VersionsPanel : public juce::Component,
                      private juce::ListBoxModel
{
public:
    VersionsPanel();

    /** Re-read the list from the project. */
    void setVersions (rust::Vec<BridgeVersion>);

    /** Wired up by the application. */
    std::function<void (const juce::String& name)> onSave;
    std::function<void (const juce::String& versionId, const juce::String& name)> onRestore;

    void paint (juce::Graphics&) override;
    void resized() override;

    int getNumVersions() const { return (int) all.size(); }

private:
    struct Row { juce::String id, name; juce::Time when; bool bounced, automatic; };
    std::vector<Row> all, versions; // newest first; those that show

    juce::ListBox list { "Versions", this };
    juce::TextEditor nameField;
    juce::TextButton saveButton { "Save Version" }, restoreButton { "Restore" };
    /** Those Backline made by itself (before a restore, for a bounce). */
    juce::ToggleButton automatic { "Show automatic ones" };

    int getNumRows() override { return (int) versions.size(); }
    void paintListBoxItem (int row, juce::Graphics&, int w, int h, bool selected) override;
    void selectedRowsChanged (int) override;
    void listBoxItemDoubleClicked (int row, const juce::MouseEvent&) override;

    void save();
    void restoreSelected();
    void choose();
};

} // namespace bl
