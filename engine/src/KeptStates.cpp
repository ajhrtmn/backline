// Installed plugins' settings between the engine and the song's folder.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "KeptStates.h"

namespace bl
{
EditBinder::StateLoader stateLoaderFor (const Project& project)
{
    return [&project] (const juce::String& hash)
    {
        juce::MemoryBlock mb;
        try
        {
            const auto bytes = project.plugin_state (toRust (hash));
            mb.append (bytes.data(), bytes.size());
        }
        catch (const std::exception& e) { log_warn (toRust ("a plugin's kept state couldn't be read: " + juce::String (e.what()))); }
        return mb;
    };
}

bool keepPluginStates (Project& project, EditBinder& binder)
{
    // While the engine still plays the Alternate that was open before, its
    // plugins' settings aren't this one's.
    if (! project.is_on_disk() || toJuce (project.alternate()) != toJuce (binder.getSong().alternate()))
        return false;
    bool kept = false;
    for (const auto& s : binder.collectPluginStates())
    {
        try
        {
            const auto hash = project.save_plugin_state (toRust (s.nodeId), s.slot,
                rust::Slice<const std::uint8_t> ((const std::uint8_t*) s.bytes.getData(), s.bytes.getSize()));
            binder.noteKeptHash (s.nodeId, s.slot, toJuce (hash));
            kept = true;
        }
        catch (const std::exception& e) { log_warn (toRust ("a plugin's state wasn't kept: " + juce::String (e.what()))); }
    }
    return kept;
}
} // namespace bl
