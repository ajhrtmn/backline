// SPDX-License-Identifier: GPL-3.0-or-later
// SongHearing: the renders that Compare by ear plays (ADR-0015, point 7),
// made while you go on working. Which, from where and in what order is
// Rust's to say (Hearing, bl-bridge/src/hearing.rs); so are their files, and
// the deck that plays them (PreviewPlugin).
#pragma once

#include "SongRender.h"

namespace bl
{

class SongHearing
{
public:
    /** `deck` is the binder's; everything here is the message thread's. */
    SongHearing (tracktion::Engine&, const Hearing& deck);
    /** Gives up what's being rendered. */
    ~SongHearing();

    /** Go on with it: sixty times a second. While nothing is compared
        that's one look. Gives whether the window has something new to show. */
    bool follow (const Project&, const std::function<SongRender::From()>&, const BridgeHearAt&);

    /** How many renders there are, done or not (tests). */
    int getNumRenders() const  { return (int) renders.size(); }

private:
    struct Render;
    tracktion::Engine& engine;
    rust::Box<Hearing> hearing;
    std::vector<std::unique_ptr<Render>> renders;
};

} // namespace bl
