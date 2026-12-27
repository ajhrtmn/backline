// SPDX-License-Identifier: GPL-3.0-or-later
// PreviewPlugin: the browser's preview (bl-bridge preview.rs, Rust), added
// to what you hear after the master's meter, and before it what Compare by ear
// plays in place of the song (hearing.rs). It takes no part in renders:
// an export, a freeze or a bounce never has a preview in it.
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** Owns a handle on the app's preview deck; shared by the binder and every
    PreviewPlugin it placed, so one still playing after a rebuild is safe. */
struct PreviewDeck
{
    PreviewDeck() : clock (song_clock_new()), deck (preview_new (*clock)) {}
    /** The song's time, for everything that keeps to it: one for the app. */
    rust::Box<SongClock> clock;
    rust::Box<Preview> deck;
    /** Compare by ear: what's played in place of the song. */
    rust::Box<Hearing> hearing { hearing_new() };
    /** What hands do to controls, noted after everything has played. */
    rust::Box<HandStamper> hands { hand_stamper_new() };
};

class PreviewPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Preview"; }
    static inline const char* xmlTypeName = "bl_preview";

    explicit PreviewPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~PreviewPlugin() override { notifyListenersOfDeletion(); }

    /** Message thread, before the plugin joins the master. */
    void setDeck (std::shared_ptr<PreviewDeck> d) { deck = std::move (d); }

    juce::String getName() const override           { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }
    bool producesAudioWhenNoAudioInput() override    { return true; }

    void initialise (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    std::shared_ptr<PreviewDeck> deck;
    double rate = 0;
};

} // namespace bl
