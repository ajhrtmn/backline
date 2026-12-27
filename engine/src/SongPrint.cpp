// SPDX-License-Identifier: GPL-3.0-or-later
#include "SongPrint.h"

namespace bl
{

SongPrint::SongPrint (tracktion::Engine& e, rust::Box<Printing> p, SongRender::From f)
    : engine (e), out (std::move (p)), stop ((*out)->stopper()), from (std::move (f)), songs ((*out)->songs()), freeze ((*out)->is_freeze())
{
}

SongPrint::~SongPrint()
{
    stop->stop();
    render = nullptr;
}

bool SongPrint::follow (const Project& project)
{
    if (problem.isNotEmpty())
        return true;
    try
    {
        if (! ready && ! (ready = project.print_ready (**out)))
            return false;
        if (render != nullptr)
        {
            if (! render->isDone())
                return false;
            problem = render->getRefusal();
            if (render->getProblem().isNotEmpty())
                problem = "It couldn't be rendered: " + render->getProblem();
            else if (render->getNumMissing() > 0)
                problem = "A sound's file is missing, so it would be silent there";
            const bool empty = render->isEmpty();
            render = nullptr;
            if (problem.isNotEmpty())
                return true;
            if (empty)
                over(); // nothing ever sounds in that one
            ++next;
        }
        if (next >= songs)
            return true;
        if (paused)
            return false;
        render.reset (new SongRender (engine, (*out)->song (next), from, *this, {}));
    }
    catch (const std::exception& e)
    {
        render = nullptr;
        problem = juce::String::fromUTF8 (e.what());
        return true;
    }
    return false;
}

void SongPrint::setPaused (bool wait)
{
    paused = wait;
    if (render != nullptr)
        render->setPaused (wait);
}

float SongPrint::getProgress() const
{
    const auto now = (float) next + (render != nullptr ? render->getProgress() : 0.0f);
    return songs > 0 ? juce::jlimit (0.0f, 1.0f, now / (float) songs) : 0.0f;
}

SongPrint::Result SongPrint::finish (Project& project, int64_t nowMs)
{
    if (problem.isEmpty() && render == nullptr && next >= songs && out.has_value())
    {
        try { return { toJuce (project.finish_printing (std::move (*std::exchange (out, std::nullopt)), nowMs)) + ".", false }; }
        catch (const std::exception& e) { problem = juce::String::fromUTF8 (e.what()); }
    }
    stop->stop();
    render = nullptr;
    out.reset();
    const juce::String wasnt = freeze ? "It wasn't frozen" : "It wasn't bounced";
    return { problem.isNotEmpty() ? wasnt + ". " + problem + "." : wasnt + ".", true };
}

} // namespace bl
