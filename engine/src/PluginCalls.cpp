// SPDX-License-Identifier: GPL-3.0-or-later
#include "PluginCalls.h"

#include <set>
#include <string>

namespace bl
{
std::atomic<void (*) (const char*, juce::uint32)> onWindowsCall { nullptr };
std::atomic<void (*) (const char*, const char*)> onPluginKnown { nullptr };

namespace
{
struct Known
{
    std::atomic<const void*> key { nullptr };
    std::atomic<const char*> host { nullptr };
};
/** One for each thread that's in a plugin. */
struct Record
{
    std::atomic<bool> taken { false }, window { false };
    std::atomic<const char*> host { nullptr };
    std::atomic<juce::uint32> doing { 0 }, since { 0 };
};
constexpr size_t most = 1 << 13, reach = 32;
Known known[most];
Record records[256];
thread_local int mine = -1, usual = 0;

size_t placeOf (const void* key) noexcept
{
    return (size_t) (((juce::uint64) (juce::pointer_sized_uint) key * 0x9e3779b97f4a7c15ull) >> 51);
}

const char* hostOf (const void* key) noexcept
{
    const auto at = placeOf (key);
    for (size_t i = 0; i < reach; ++i)
        if (auto& k = known[(at + i) % most]; k.key.load (std::memory_order_acquire) == key)
            return k.host.load (std::memory_order_relaxed);
    return nullptr;
}
} // namespace

juce::String hostName (const juce::PluginDescription& d)  { return d.pluginFormatName + ":" + d.name; }

void pluginIs (const void* key, const juce::PluginDescription& d)
{
    // Names stay for good: a crash may want one at any time. There are only
    // as many as there are plugins.
    static std::set<std::string> names;
    const auto [name, isNew] = names.insert (hostName (d).toStdString());
    if (isNew)
        if (auto* tell = onPluginKnown.load())
        {
            auto module = d.fileOrIdentifier.replaceCharacter ('\\', '/').fromLastOccurrenceOf ("/", false, false);
            // A Mac's Audio Units say what they are, not where.
            if (d.pluginFormatName == "AudioUnit" || module.isEmpty())
                module = d.name;
            else if (module.containsChar ('.'))
                module = module.upToLastOccurrenceOf (".", false, false);
            tell (name->c_str(), module.toRawUTF8());
        }
    const auto at = placeOf (key);
    auto* place = &known[at];
    for (size_t i = 0; i < reach; ++i)
    {
        auto& k = known[(at + i) % most];
        const auto* there = k.key.load();
        if (there == key || there == nullptr)
        {
            place = &k;
            break;
        }
    }
    place->host = name->c_str();
    place->key.store (key, std::memory_order_release);
}

InPlugin::InPlugin (const void* key, Doing doing) noexcept : record (mine)
{
    const auto* host = hostOf (key);
    if (record < 0 && host != nullptr)
        for (int i = 0; i < (int) std::size (records); ++i)
        {
            const int r = (usual + i) % (int) std::size (records);
            if (! records[r].taken.exchange (true, std::memory_order_acquire))
            {
                record = mine = usual = r;
                first = true;
                records[r].window = juce::MessageManager::existsAndIsCurrentThread();
                break;
            }
        }
    if (record < 0)
        return;
    auto& r = records[record];
    hostBefore = r.host;
    doingBefore = r.doing;
    sinceBefore = r.since;
    r.doing = (juce::uint32) doing;
    r.since = juce::Time::getMillisecondCounter();
    r.host = host != nullptr ? host : hostBefore;
    if (r.window)
        if (auto* tell = onWindowsCall.load())
            tell (r.host, (juce::uint32) doing);
}

InPlugin::~InPlugin() noexcept
{
    if (record < 0)
        return;
    auto& r = records[record];
    r.host = first ? nullptr : hostBefore;
    r.doing = doingBefore;
    r.since = sinceBefore;
    if (r.window)
        if (auto* tell = onWindowsCall.load())
            tell (r.host, doingBefore);
    if (first)
    {
        mine = -1;
        r.taken.store (false, std::memory_order_release);
    }
}

static PluginCall read (const Record& r) noexcept
{
    PluginCall c;
    c.host = r.host;
    c.doing = (Doing) r.doing.load();
    c.since = r.since;
    c.window = r.window;
    return c;
}

int callsIntoPlugins (PluginCall* out, int mostCalls) noexcept
{
    int n = 0;
    for (auto& r : records)
        if (n < mostCalls && r.taken)
            if (const auto c = read (r); c.host != nullptr)
                out[n++] = c;
    return n;
}

PluginCall thisThreadsCall() noexcept  { return mine >= 0 ? read (records[mine]) : PluginCall(); }
} // namespace bl
