// SPDX-License-Identifier: GPL-3.0-or-later
#include "DevNotes.h"

namespace bl
{

juce::String devNoteSlug (const juce::String& text)
{
    juce::String out;
    int words = 0;
    bool inWord = false;
    for (auto c : text.toLowerCase())
    {
        if (juce::CharacterFunctions::isLetterOrDigit (c))
        {
            if (! inWord && ++words > 6)
                break;
            if (! inWord && out.isNotEmpty())
                out << '-';
            out << c;
            inWord = true;
        }
        else
        {
            inWord = false;
        }
        if (out.length() >= 48)
            break;
    }
    return out.isEmpty() ? juce::String ("note") : out;
}

static juce::String formatTime (double seconds)
{
    auto mins = (int) (seconds / 60.0);
    return juce::String (mins) + ":" + juce::String (seconds - mins * 60.0, 3).paddedLeft ('0', 6);
}

juce::File writeDevNote (const juce::File& dir, const DevNote& n, const juce::Image& screenshot)
{
    auto base = n.when.formatted ("%Y-%m-%d %H%M%S") + " " + devNoteSlug (n.text);
    auto folder = dir.getChildFile (base);
    for (int i = 2; folder.exists(); ++i)
        folder = dir.getChildFile (base + " " + juce::String (i));
    if (! folder.createDirectory())
        return {};

    juce::String md;
    md << "# Dev note\n\n" << n.text.trim() << "\n\n"
       << "- When: " << n.when.toISO8601 (true) << "\n"
       << "- Build: " << n.buildVersion << "\n"
       << "- Project: " << (n.projectTitle.isEmpty() ? juce::String ("(untitled)") : n.projectTitle)
       << (n.projectPath.isEmpty() ? juce::String (" (not saved)") : " at " + n.projectPath) << "\n"
       << "- Playhead: " << formatTime (n.playheadSeconds) << "\n";
    if (n.versionId.isNotEmpty())
        md << "- Version: " << n.versionId << "\n";
    md << "- OS: " << juce::SystemStats::getOperatingSystemName() << ", "
       << juce::SystemStats::getNumCpus() << " CPUs\n";

    bool ok = folder.getChildFile ("note.md").replaceWithText (md, false, false, "\n");
    ok = folder.getChildFile ("log.txt").replaceWithText (n.recentLog.joinIntoString ("\n") + "\n", false, false, "\n") && ok;

    if (screenshot.isValid())
    {
        juce::FileOutputStream out (folder.getChildFile ("screen.png"));
        juce::PNGImageFormat png;
        ok = out.openedOk() && png.writeImageToStream (screenshot, out) && ok;
    }
    return ok ? folder : juce::File();
}

} // namespace bl
