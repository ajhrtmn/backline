// SPDX-License-Identifier: GPL-3.0-or-later
#include "Microphone.h"

#ifdef _WIN32
 #ifndef NOMINMAX
  #define NOMINMAX
 #endif
 #include <windows.h>
 #include <shellapi.h>
 #include <string>
#endif

namespace bl
{

#ifdef _WIN32
/** Windows keeps "Allow" or "Deny" for the computer, the person, and all
    programs that aren't from its shop. Read only. */
static bool denied (HKEY root, const wchar_t* below)
{
    const std::wstring key = std::wstring (L"Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone") + below;
    wchar_t value[16] {};
    DWORD size = sizeof (value) - sizeof (wchar_t);
    return RegGetValueW (root, key.c_str(), L"Value", RRF_RT_REG_SZ, nullptr, value, &size) == ERROR_SUCCESS && std::wstring (value) == L"Deny";
}

MayHear mayHear()
{
    const bool no = denied (HKEY_LOCAL_MACHINE, L"") || denied (HKEY_CURRENT_USER, L"") || denied (HKEY_CURRENT_USER, L"\\NonPackaged");
    return no ? MayHear::refused : MayHear::yes;
}

bool openMicrophoneSettings()
{
    return reinterpret_cast<INT_PTR> (ShellExecuteW (nullptr, L"open", L"ms-settings:privacy-microphone", nullptr, nullptr, SW_SHOWNORMAL)) > 32;
}
#else
MayHear mayHear()              { return MayHear::yes; }
bool openMicrophoneSettings()  { return false; }
#endif

void askToHear (std::function<void (bool)> then)  { then (mayHear() == MayHear::yes); }

} // namespace bl
