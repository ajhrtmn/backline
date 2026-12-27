// SPDX-License-Identifier: GPL-3.0-or-later
#include "SongExport.h"

namespace bl
{

SongExport::SongExport (tracktion::Engine& engine, const Project& project, const EditBinder::AssetResolver& files, rust::Box<Export> file)
    : out (std::move (file)),
      render (new SongRender (engine, project.engine_song_kept (*engine_song_blank()), { files, stateLoaderFor (project) }, *this, {}))
{
}

SongExport::~SongExport()
{
    render = nullptr;
}

SongExport::Result SongExport::finish()
{
    const auto end = (uint64_t) render->getSongEnd();
    const auto silent = (uint32_t) render->getNumMissing();
    const bool done = render->isDone();
    auto problem = render->getRefusal();
    if (render->isEmpty())
        problem = "There's nothing in the song to export yet.";
    else if (render->getProblem().isNotEmpty())
        problem = "The song couldn't be exported: " + render->getProblem() + ".";
    render = nullptr;
    if (problem.isEmpty() && done && out.has_value())
    {
        try { return { toJuce (finish_export (std::move (*std::exchange (out, std::nullopt)), end, silent)), false }; }
        catch (const std::exception& e) { problem = juce::String::fromUTF8 (e.what()); }
    }
    out.reset();
    return { problem.isNotEmpty() ? problem : juce::String ("The export was stopped."), true };
}

} // namespace bl
