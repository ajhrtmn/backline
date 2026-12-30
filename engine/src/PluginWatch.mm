// The Mac's half of otherWindowsToFront.
// SPDX-License-Identifier: GPL-3.0-or-later
#import <AppKit/AppKit.h>

namespace bl
{
void otherWindowsToFront();

void otherWindowsToFront()
{
    // JUCE's own windows are of classes it makes, named after it.
    [NSApp activateIgnoringOtherApps: YES];
    for (NSWindow* w in [NSApp windows])
        if ([w isVisible] && ! [NSStringFromClass ([w class]) hasPrefix: @"JUCE"])
            [w orderFrontRegardless];
}
} // namespace bl
