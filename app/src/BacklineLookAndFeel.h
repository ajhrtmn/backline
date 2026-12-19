// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"
#include "bl/Tokens.h"

namespace bl
{

/** Colours and fonts from design/tokens.json (the Stripline design system). */
struct Theme
{
    static juce::Colour colour (uint32_t argb) { return juce::Colour (argb); }

    static juce::Font ui (float size, bool bold = false);
    static juce::Font value (float size);
    static juce::Font display (float size);

    /** Token type size by index (0 = smallest). */
    static float size (int index) { return tokens::type::sizes[index]; }
    static int space (int index)  { return tokens::space[index]; }

    /** A rounded rectangle with different radii per corner (the aero/tile shapes). */
    static juce::Path corners (juce::Rectangle<float>, tokens::radius::Corners);
};

class BacklineLookAndFeel : public juce::LookAndFeel_V4
{
public:
    BacklineLookAndFeel();
    juce::Typeface::Ptr getTypefaceForFont (const juce::Font&) override;
};

} // namespace bl
