// SPDX-License-Identifier: GPL-3.0-or-later
#include "VersionsPanel.h"

namespace bl
{

using namespace tokens;

VersionsPanel::VersionsPanel()
{
    list.setRowHeight (40);
    list.setColour (juce::ListBox::backgroundColourId, Theme::colour (color::bg));
    addAndMakeVisible (list);

    nameField.setTextToShowWhenEmpty ("Name this Version, e.g. \"rough mix for the band\"", Theme::colour (color::muted));
    nameField.setFont (Theme::ui (Theme::size (2)));
    nameField.onReturnKey = [this] { save(); };
    addAndMakeVisible (nameField);

    saveButton.onClick = [this] { save(); };
    restoreButton.onClick = [this] { restoreSelected(); };
    restoreButton.setEnabled (false);
    addAndMakeVisible (saveButton);
    addAndMakeVisible (restoreButton);

    setSize (520, 480);
}

void VersionsPanel::setVersions (rust::Vec<BridgeVersion> vs)
{
    versions.clear();
    for (const auto& v : vs)
        versions.push_back (Row { toJuce (v.id), toJuce (v.name), juce::Time ((juce::int64) v.created_ms), v.bounced });
    std::reverse (versions.begin(), versions.end()); // newest first
    list.updateContent();
    list.deselectAllRows();
    restoreButton.setEnabled (false);
    repaint();
}

void VersionsPanel::paint (juce::Graphics& g)
{
    g.fillAll (Theme::colour (color::panel));
    if (versions.empty())
    {
        g.setColour (Theme::colour (color::muted));
        g.setFont (Theme::ui (Theme::size (2)));
        g.drawFittedText ("No Versions yet. Save one whenever the song is somewhere you might want to come back to.",
                          list.getBounds().reduced (24), juce::Justification::centred, 3);
    }
}

void VersionsPanel::resized()
{
    auto r = getLocalBounds().reduced (Theme::space (3));
    auto top = r.removeFromTop (32);
    saveButton.setBounds (top.removeFromRight (130));
    top.removeFromRight (Theme::space (2));
    nameField.setBounds (top);

    r.removeFromTop (Theme::space (3));
    auto bottom = r.removeFromBottom (32);
    restoreButton.setBounds (bottom.removeFromRight (130));
    r.removeFromBottom (Theme::space (2));
    list.setBounds (r);
}

void VersionsPanel::paintListBoxItem (int row, juce::Graphics& g, int w, int h, bool selected)
{
    if (! juce::isPositiveAndBelow (row, (int) versions.size()))
        return;
    const auto& v = versions[(size_t) row];
    if (selected)
        g.fillAll (Theme::colour (color::raise));
    g.setColour (Theme::colour (color::line));
    g.fillRect (0, h - 1, w, 1);

    g.setColour (Theme::colour (color::text));
    g.setFont (Theme::ui (Theme::size (3), true));
    g.drawText (v.name.isEmpty() ? juce::String ("(unnamed)") : v.name, 12, 0, w - (v.bounced ? 280 : 200), h, juce::Justification::centredLeft);

    g.setColour (Theme::colour (color::muted));
    g.setFont (Theme::value (Theme::size (1)));
    if (v.bounced) // the song as it was before one
        g.drawText ("BOUNCE", w - 260, 0, 80, h, juce::Justification::centredLeft);
    g.drawText (v.when.formatted ("%b %d  %H:%M"), w - 180, 0, 168, h, juce::Justification::centredRight);
}

void VersionsPanel::selectedRowsChanged (int row)
{
    restoreButton.setEnabled (juce::isPositiveAndBelow (row, (int) versions.size()));
}

void VersionsPanel::listBoxItemDoubleClicked (int, const juce::MouseEvent&)
{
    restoreSelected();
}

void VersionsPanel::save()
{
    auto name = nameField.getText().trim();
    if (name.isEmpty())
        name = "Version " + juce::Time::getCurrentTime().formatted ("%b %d %H:%M");
    if (onSave)
        onSave (name);
    nameField.clear();
}

void VersionsPanel::restoreSelected()
{
    auto row = list.getSelectedRow();
    if (juce::isPositiveAndBelow (row, (int) versions.size()) && onRestore)
        onRestore (versions[(size_t) row].id, versions[(size_t) row].name);
}

} // namespace bl
