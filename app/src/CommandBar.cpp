// SPDX-License-Identifier: GPL-3.0-or-later
#include "CommandBar.h"

namespace bl
{

using namespace tokens;

CommandBar::CommandBar()
{
    input.setFont (Theme::value (Theme::size (3)));
    input.setTextToShowWhenEmpty ("Type a command, e.g. track.add audio \"Lead Vox\"   ·   help   ·   Esc to close",
                                  Theme::colour (color::muted));
    input.setColour (juce::TextEditor::backgroundColourId, Theme::colour (color::bg));
    input.setColour (juce::TextEditor::textColourId, Theme::colour (color::text));
    input.setColour (juce::TextEditor::outlineColourId, Theme::colour (color::line));
    input.setColour (juce::TextEditor::focusedOutlineColourId, Theme::colour (color::accent));
    input.setEscapeAndReturnKeysConsumed (true);
    input.addListener (this);
    input.addKeyListener (this); // Up/Down for history, before the editor moves the caret
    addAndMakeVisible (input);

    answer.setFont (Theme::ui (Theme::size (1)));
    answer.setColour (juce::Label::textColourId, Theme::colour (color::muted));
    addAndMakeVisible (answer);
    setWantsKeyboardFocus (false);
}

void CommandBar::open()
{
    setVisible (true);
    historyIndex = history.size();
    input.grabKeyboardFocus();
}

void CommandBar::close()
{
    setVisible (false);
    if (onClose) onClose();
}

CommandBar::Result CommandBar::runLine (const juce::String& line)
{
    auto text = line.trim();
    if (text.isEmpty())
        return {};
    if (history.isEmpty() || history[history.size() - 1] != text)
        history.add (text);
    while (history.size() > 200)
        history.remove (0);
    historyIndex = history.size();

    Result r { false, "Commands aren't connected yet." };
    if (onRun)
        r = onRun (text);
    lastOk = r.ok;
    // Long answers (help, tracks) show their first lines; the full text is in the log.
    auto lines = juce::StringArray::fromLines (r.message);
    auto shown = lines.size() > 1 ? lines[0] + "   (+" + juce::String (lines.size() - 1) + " more lines in the log)" : r.message;
    answer.setText (shown, juce::dontSendNotification);
    answer.setColour (juce::Label::textColourId, Theme::colour (r.ok ? color::muted : color::clip));
    return r;
}

void CommandBar::textEditorReturnKeyPressed (juce::TextEditor&)
{
    auto r = runLine (input.getText());
    if (r.ok)
        input.clear();
}

void CommandBar::textEditorEscapeKeyPressed (juce::TextEditor&) { close(); }

bool CommandBar::keyPressed (const juce::KeyPress& k, juce::Component*)
{
    if (history.isEmpty())
        return false;
    if (k == juce::KeyPress::upKey)   historyIndex = juce::jmax (0, historyIndex - 1);
    else if (k == juce::KeyPress::downKey) historyIndex = juce::jmin (history.size(), historyIndex + 1);
    else return false;
    input.setText (historyIndex < history.size() ? history[historyIndex] : juce::String(), false);
    input.moveCaretToEnd();
    return true;
}

void CommandBar::paint (juce::Graphics& g)
{
    g.fillAll (Theme::colour (color::panel));
    g.setColour (Theme::colour (color::line));
    g.fillRect (getLocalBounds().removeFromBottom (1));
}

void CommandBar::resized()
{
    auto r = getLocalBounds().reduced (Theme::space (2), Theme::space (1));
    input.setBounds (r.removeFromTop (30));
    answer.setBounds (r);
}

} // namespace bl
