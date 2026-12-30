// SPDX-License-Identifier: GPL-3.0-or-later
#include "Microphone.h"

#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>

namespace bl
{

MayHear mayHear()
{
    if (@available (macOS 10.14, *))
        switch ([AVCaptureDevice authorizationStatusForMediaType: AVMediaTypeAudio])
        {
            case AVAuthorizationStatusNotDetermined: return MayHear::notAsked;
            case AVAuthorizationStatusDenied:
            case AVAuthorizationStatusRestricted:    return MayHear::refused;
            case AVAuthorizationStatusAuthorized:    return MayHear::yes;
        }
    return MayHear::yes;
}

void askToHear (std::function<void (bool)> then)
{
    if (@available (macOS 10.14, *))
        [AVCaptureDevice requestAccessForMediaType: AVMediaTypeAudio completionHandler: ^(BOOL yes) { then (yes == YES); }];
    else
        then (true);
}

bool openMicrophoneSettings()
{
    NSURL* page = [NSURL URLWithString: @"x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"];
    return [[NSWorkspace sharedWorkspace] openURL: page] == YES;
}

} // namespace bl
