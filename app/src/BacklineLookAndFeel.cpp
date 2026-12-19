// SPDX-License-Identifier: GPL-3.0-or-later
#include "BacklineLookAndFeel.h"
#include "BacklineFonts.h"

namespace bl
{

namespace
{
    struct Faces
    {
        juce::Typeface::Ptr inter = juce::Typeface::createSystemTypefaceFor (BacklineFonts::inter400_ttf, BacklineFonts::inter400_ttfSize);
        juce::Typeface::Ptr interBold = juce::Typeface::createSystemTypefaceFor (BacklineFonts::inter600_ttf, BacklineFonts::inter600_ttfSize);
        juce::Typeface::Ptr mono = juce::Typeface::createSystemTypefaceFor (BacklineFonts::jetbrainsmono400_ttf, BacklineFonts::jetbrainsmono400_ttfSize);
        juce::Typeface::Ptr display = juce::Typeface::createSystemTypefaceFor (BacklineFonts::cinzel600_ttf, BacklineFonts::cinzel600_ttfSize);
    };

    Faces& faces()
    {
        static Faces f;
        return f;
    }
}

juce::Font Theme::ui (float size, bool bold)
{
    return juce::Font (juce::FontOptions (bold ? faces().interBold : faces().inter).withHeight (size));
}

juce::Font Theme::value (float size)
{
    return juce::Font (juce::FontOptions (faces().mono).withHeight (size));
}

juce::Font Theme::display (float size)
{
    return juce::Font (juce::FontOptions (faces().display).withHeight (size));
}

juce::Path Theme::corners (juce::Rectangle<float> r, tokens::radius::Corners c)
{
    const float maxR = juce::jmin (r.getWidth(), r.getHeight()) * 0.5f;
    auto clampR = [maxR] (float v) { return juce::jmin (v, maxR); };
    const float tl = clampR (c.tl), tr = clampR (c.tr), br = clampR (c.br), bl = clampR (c.bl);

    juce::Path p;
    p.startNewSubPath (r.getX() + tl, r.getY());
    p.lineTo (r.getRight() - tr, r.getY());
    p.quadraticTo (r.getRight(), r.getY(), r.getRight(), r.getY() + tr);
    p.lineTo (r.getRight(), r.getBottom() - br);
    p.quadraticTo (r.getRight(), r.getBottom(), r.getRight() - br, r.getBottom());
    p.lineTo (r.getX() + bl, r.getBottom());
    p.quadraticTo (r.getX(), r.getBottom(), r.getX(), r.getBottom() - bl);
    p.lineTo (r.getX(), r.getY() + tl);
    p.quadraticTo (r.getX(), r.getY(), r.getX() + tl, r.getY());
    p.closeSubPath();
    return p;
}

BacklineLookAndFeel::BacklineLookAndFeel()
{
    using namespace tokens::color;
    auto c = [] (uint32_t v) { return juce::Colour (v); };

    setColour (juce::ResizableWindow::backgroundColourId, c (bg));
    setColour (juce::DocumentWindow::textColourId, c (text));
    setColour (juce::Label::textColourId, c (text));
    setColour (juce::TextButton::buttonColourId, c (raise));
    setColour (juce::TextButton::buttonOnColourId, c (signal));
    setColour (juce::TextButton::textColourOffId, c (text));
    setColour (juce::TextButton::textColourOnId, c (bg));
    setColour (juce::ListBox::backgroundColourId, c (panel));
    setColour (juce::ScrollBar::thumbColourId, c (line));
    setColour (juce::AlertWindow::backgroundColourId, c (panel));
    setColour (juce::AlertWindow::textColourId, c (text));
    setColour (juce::TextEditor::backgroundColourId, c (panel));
    setColour (juce::TextEditor::textColourId, c (text));
    setColour (juce::TextEditor::outlineColourId, c (line));

    getCurrentColourScheme().setUIColour (ColourScheme::windowBackground, c (bg));
    getCurrentColourScheme().setUIColour (ColourScheme::widgetBackground, c (raise));
    getCurrentColourScheme().setUIColour (ColourScheme::menuBackground, c (panel));
    getCurrentColourScheme().setUIColour (ColourScheme::outline, c (line));
    getCurrentColourScheme().setUIColour (ColourScheme::defaultText, c (text));
    getCurrentColourScheme().setUIColour (ColourScheme::highlightedFill, c (signal));
    getCurrentColourScheme().setUIColour (ColourScheme::menuText, c (text));
}

juce::Typeface::Ptr BacklineLookAndFeel::getTypefaceForFont (const juce::Font& f)
{
    // Every default-font request (window titles, alerts, menus) uses Inter.
    if (f.getTypefaceName() == juce::Font::getDefaultSansSerifFontName())
        return f.isBold() ? faces().interBold : faces().inter;
    return LookAndFeel_V4::getTypefaceForFont (f);
}

} // namespace bl
