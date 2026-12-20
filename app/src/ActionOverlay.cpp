// SPDX-License-Identifier: GPL-3.0-or-later
#include "ActionOverlay.h"

namespace bl
{

using namespace tokens;

ActionOverlay::ActionOverlay()
{
    setInterceptsMouseClicks (false, false);
}

void ActionOverlay::add (const juce::String& what, const juce::String& keys)
{
    auto safe = toJuce (redact_text (toRust (what)));
    // One line each: a pasted script shows as its first line.
    safe = safe.upToFirstOccurrenceOf ("\n", false, false).substring (0, 160);
    items.push_back ({ safe, keys, now() });
    while ((int) items.size() > maxLines)
        items.pop_front();
    startTimerHz (30);
    repaint();
}

void ActionOverlay::clear()
{
    items.clear();
    stopTimer();
    repaint();
}

void ActionOverlay::timerCallback()
{
    auto t = now();
    while (! items.empty() && t - items.front().at > showSeconds + fadeSeconds)
        items.pop_front();
    if (items.empty())
        stopTimer();
    repaint();
}

void ActionOverlay::paint (juce::Graphics& g)
{
    const int lineH = 30;
    auto t = now();
    auto row = getLocalBounds().removeFromBottom (lineH);
    for (auto it = items.rbegin(); it != items.rend(); ++it)
    {
        auto age = t - it->at;
        auto alpha = (float) juce::jlimit (0.0, 1.0, 1.0 - (age - showSeconds) / fadeSeconds);
        auto fontWhat = Theme::value (Theme::size (3));
        auto fontKeys = Theme::ui (Theme::size (1), true);
        auto keysW = it->keys.isEmpty() ? 0 : juce::GlyphArrangement::getStringWidthInt (fontKeys, it->keys) + Theme::space (2);
        auto textW = juce::GlyphArrangement::getStringWidthInt (fontWhat, it->what);
        auto box = row.withWidth (juce::jmin (row.getWidth(), textW + keysW + Theme::space (3) * 2)).reduced (0, 2).toFloat();

        g.setColour (Theme::colour (color::panel).withAlpha (0.92f * alpha));
        g.fillPath (Theme::corners (box, radius::tile));
        g.setColour (Theme::colour (color::line).withAlpha (alpha));
        g.strokePath (Theme::corners (box, radius::tile), juce::PathStrokeType (1.0f));

        auto inner = box.toNearestInt().reduced (Theme::space (3), 0);
        if (keysW > 0)
        {
            auto k = inner.removeFromRight (keysW).withTrimmedLeft (Theme::space (2)).toFloat().reduced (0, 5);
            g.setColour (Theme::colour (color::raise).withAlpha (alpha));
            g.fillRoundedRectangle (k, radius::control);
            g.setColour (Theme::colour (color::accent).withAlpha (alpha));
            g.setFont (fontKeys);
            g.drawText (it->keys, k, juce::Justification::centred);
        }
        g.setColour (Theme::colour (color::text).withAlpha (alpha));
        g.setFont (fontWhat);
        g.drawText (it->what, inner, juce::Justification::centredLeft, true);

        row.translate (0, -lineH);
        if (row.getY() < 0)
            break;
    }
}

} // namespace bl
