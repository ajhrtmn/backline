// Made-up audio interfaces, for what real ones do at the worst time: they're
// unplugged and plugged in again, taken by another program, set to another
// rate, get stuck, or bring nothing. Each runs on a thread of its own, some
// times faster than a real one.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "Stage.h"

#include <mutex>
#include <set>

namespace
{
/** All the interfaces there are, plugged in or not, and what they do. */
struct Desk
{
    struct Box
    {
        juce::String name;
        double rate = 48000.0;
        bool plugged = true, taken = false;
    };
    mutable std::mutex lock;
    std::vector<Box> boxes { { "Laptop" }, { "Desk" } };
    /** What comes in on every input, and the loudest that went out lately. */
    std::atomic<float> sings { 0.25f }, out { 0.0f };
    /** No block comes until it's opened again. */
    std::atomic<bool> stuck { false };
    std::atomic<int> late { 0 }, opened { 0 };

    std::optional<Box> find (const juce::String& name) const
    {
        const std::scoped_lock sl (lock);
        for (const auto& b : boxes)
            if (b.name == name && b.plugged)
                return b;
        return {};
    }
    void change (const juce::String& name, const std::function<void (Box&)>& how)
    {
        const std::scoped_lock sl (lock);
        for (auto& b : boxes)
            if (b.name == name)
                how (b);
    }
};

struct MadeUpInterface : juce::AudioIODevice
{
    MadeUpInterface (Desk& d, const juce::String& name) : juce::AudioIODevice (name, "Made up"), desk (d) {}
    ~MadeUpInterface() override { close(); }

    juce::StringArray getOutputChannelNames() override { return { "1", "2" }; }
    juce::StringArray getInputChannelNames() override  { return { "1", "2" }; }
    juce::Array<double> getAvailableSampleRates() override { return { 44100.0, 48000.0 }; }
    juce::Array<int> getAvailableBufferSizes() override    { return { block }; }
    int getDefaultBufferSize() override { return block; }

    juce::String open (const juce::BigInteger& in, const juce::BigInteger& o, double hz, int) override
    {
        close();
        const auto box = desk.find (getName());
        if (! box || box->taken)
            return getName() + " can't be opened";
        rateNow = hz > 0 ? hz : box->rate;
        desk.change (getName(), [&] (Desk::Box& b) { b.rate = rateNow; });
        ins = in;
        outs = o;
        desk.stuck = false;
        ++desk.opened;
        isIt = true;
        return {};
    }
    void close() override { stop(); isIt = false; }
    bool isOpen() override { return isIt; }
    void start (juce::AudioIODeviceCallback* c) override
    {
        stop();
        if (c == nullptr || ! isIt)
            return;
        c->audioDeviceAboutToStart (this);
        callback = c;
        running = true;
        thread = std::thread ([this, c] { turn (*c); });
    }
    void stop() override
    {
        running = false;
        if (thread.joinable())
            thread.join();
        if (auto* c = std::exchange (callback, nullptr))
            c->audioDeviceStopped();
    }
    bool isPlaying() override { return callback != nullptr; }
    juce::String getLastError() override { return {}; }
    int getCurrentBufferSizeSamples() override { return block; }
    double getCurrentSampleRate() override { return rateNow; }
    int getCurrentBitDepth() override { return 24; }
    juce::BigInteger getActiveOutputChannels() const override { return outs; }
    juce::BigInteger getActiveInputChannels() const override  { return ins; }
    int getOutputLatencyInSamples() override { return 0; }
    int getInputLatencyInSamples() override  { return 0; }
    int getXRunCount() const noexcept override { return desk.late; }

    /** Another program set the rate: it starts again at that one. */
    void follow (double hz)
    {
        auto* c = callback;
        stop();
        rateNow = hz;
        if (c != nullptr)
            start (c);
    }

private:
    Desk& desk;
    juce::BigInteger ins, outs;
    std::atomic<double> rateNow { 48000.0 };
    std::atomic<bool> running { false }, isIt { false };
    juce::AudioIODeviceCallback* callback = nullptr;
    std::thread thread;

    void turn (juce::AudioIODeviceCallback& c)
    {
        const int nIn = ins.countNumberOfSetBits(), nOut = outs.countNumberOfSetBits();
        juce::AudioBuffer<float> in (juce::jmax (1, nIn), block), o (juce::jmax (1, nOut), block);
        while (running)
        {
            const auto box = desk.find (getName());
            if (box && ! box->taken && ! desk.stuck)
            {
                for (int ch = 0; ch < in.getNumChannels(); ++ch)
                    juce::FloatVectorOperations::fill (in.getWritePointer (ch), desk.sings, block);
                o.clear();
                c.audioDeviceIOCallbackWithContext (in.getArrayOfReadPointers(), nIn, o.getArrayOfWritePointers(), nOut, block, {});
                desk.out = juce::jmax (desk.out * 0.9f, o.getMagnitude (0, block));
            }
            std::this_thread::sleep_for (std::chrono::microseconds (900));
        }
    }
};

struct MadeUpInterfaces : juce::AudioIODeviceType
{
    /** `tells`: as a Mac and Windows do, and Linux doesn't. */
    MadeUpInterfaces (Desk& d, bool t) : juce::AudioIODeviceType ("Made up"), desk (d), tells (t) {}

    void scanForDevices() override
    {
        const std::scoped_lock sl (desk.lock);
        names.clear();
        for (const auto& b : desk.boxes)
            if (b.plugged)
                names.add (b.name);
    }
    juce::StringArray getDeviceNames (bool) const override { return names; }
    int getDefaultDeviceIndex (bool) const override { return names.isEmpty() ? -1 : 0; }
    int getIndexOfDevice (juce::AudioIODevice* d, bool) const override { return d != nullptr ? names.indexOf (d->getName()) : -1; }
    bool hasSeparateInputsAndOutputs() const override { return true; }
    juce::AudioIODevice* createDevice (const juce::String& o, const juce::String& i) override
    {
        return new MadeUpInterface (desk, o.isNotEmpty() ? o : i);
    }

    void plug (const juce::String& name, bool in)
    {
        desk.change (name, [in] (Desk::Box& b) { b.plugged = in; });
        if (! tells)
            return;
        scanForDevices();
        callDeviceChangeListeners();
    }
    void told()  { callDeviceChangeListeners(); }

    Desk& desk;
    const bool tells;
    juce::StringArray names;
};
} // namespace
