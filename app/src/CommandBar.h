// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineLookAndFeel.h"

namespace bl
{

/** The command bar (Ctrl/Cmd+K): type any command the `backline` CLI takes
    (ADR-0004), e.g. `fader.set "Lead Vox" -3`. Enter runs it and shows the
    answer; Up/Down walk this session's history; Escape closes. */
class CommandBar : public juce::Component,
                   private juce::TextEditor::Listener,
                   private juce::KeyListener
{
public:
    CommandBar();

    struct Result { bool ok = true; juce::String message; };

    /** Runs one line; wired up by the application. */
    std::function<Result (const juce::String& line)> onRun;
    /** Called when the bar closes, so focus can go back to the arrange view. */
    std::function<void()> onClose;

    void open();
    void close();

    /** Run a line as if typed (tests, the smoke test). */
    Result runLine (const juce::String& line);
    juce::String getLastMessage() const { return answer.getText(); }

    void paint (juce::Graphics&) override;
    void resized() override;

    static constexpr int height = 64;

private:
    juce::TextEditor input;
    juce::Label answer;
    bool lastOk = true;
    juce::StringArray history;
    int historyIndex = 0;

    void textEditorReturnKeyPressed (juce::TextEditor&) override;
    void textEditorEscapeKeyPressed (juce::TextEditor&) override;
    bool keyPressed (const juce::KeyPress&, juce::Component*) override;
};

} // namespace bl
