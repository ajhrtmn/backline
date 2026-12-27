// Playing and recording on a real audio interface (M1's device exit tests).
// Off unless BL_DEVICE names one, because it opens your interface:
//   BL_DEVICE="Universal Audio Thunderbolt" BL_DEVICE_OUT=3 BL_DEVICE_IN=5
//   BacklineTests --only "real device"
// BL_DEVICE_OUT is the first of the two outputs it plays on, BL_DEVICE_IN the
// input that hears the first of them, through a cable or inside the interface.
// The sound is very quiet (-54 dBFS at most), in case someone is listening.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Stage.h"
#include "Usage.h"

namespace
{
/** Each sample says where in the song it is, in whole 24-bit steps. */
constexpr int devicePeriod = 16381;
constexpr float deviceStep = 1.0f / 8388608.0f;

juce::String wantedDevice()  { return juce::SystemStats::getEnvironmentVariable ("BL_DEVICE", {}); }

/** A song in a folder, on the interface itself. */
struct OnDevice
{
    te::Engine engine { std::make_unique<bl::EngineSettings> ("BacklineDeviceTests"), nullptr, std::make_unique<HeadlessBehaviour>() };
    juce::File dir = juce::File::createTempFile ("device");
    juce::TemporaryFile code { ".wav" };
    rust::Box<bl::Project> song { bl::project_create_at (bl::toRust (dir.getFullPathName()), "Device") };
    std::unique_ptr<te::Edit> edit;
    std::unique_ptr<bl::EditBinder> binder;
    std::unique_ptr<bl::Recorder> rec;
    std::unique_ptr<bl::Transport> transport;
    juce::String lost, refused;
    double rateBefore = 0;

    te::DeviceManager& devices()  { return engine.getDeviceManager(); }
    juce::AudioIODevice* device() { return devices().deviceManager.getCurrentAudioDevice(); }

    /** The interface's rate before anything here has opened it: opening it
        without asking for a rate can change that already. */
    double rateNow()
    {
        for (auto* type : devices().deviceManager.getAvailableDeviceTypes())
        {
            type->scanForDevices();
            if (! type->getDeviceNames (false).contains (wantedDevice()))
                continue;
            const std::unique_ptr<juce::AudioIODevice> d (type->createDevice (wantedDevice(), wantedDevice()));
            if (d != nullptr)
                return d->getCurrentSampleRate();
        }
        return 0;
    }

    /** Why it couldn't be opened as asked; empty if it is. */
    juce::String open (int blockSize)
    {
        rateBefore = rateNow();
        // How long a late block's silence would be is not what's measured.
        devices().setCpuLimitBeforeMuting (std::numeric_limits<double>::max());
        devices().initialise (0, 0);
        juce::AudioDeviceManager::AudioDeviceSetup s;
        s.inputDeviceName = s.outputDeviceName = wantedDevice();
        s.useDefaultInputChannels = s.useDefaultOutputChannels = false;
        s.inputChannels.setBit (fromEnvironment ("BL_DEVICE_IN", 1) - 1);
        s.outputChannels.setRange (fromEnvironment ("BL_DEVICE_OUT", 1) - 1, 2, true);
        if (auto why = devices().deviceManager.setAudioDeviceSetup (s, true); why.isNotEmpty())
            return why;
        if (device() == nullptr)
            return "it didn't open";
        s.sampleRate = rate;
        s.bufferSize = blockSize;
        if (auto why = devices().deviceManager.setAudioDeviceSetup (s, true); why.isNotEmpty())
            return why;
        devices().dispatchPendingUpdates();
        juce::MessageManager::getInstance()->runDispatchLoopUntil (300);
        devices().dispatchPendingUpdates();
        auto* d = device();
        if (d == nullptr)
            return "it closed again";
        std::cout << "  " << d->getName() << ": " << d->getCurrentSampleRate() << " Hz, " << d->getCurrentBufferSizeSamples()
                  << " samples, says " << d->getInputLatencyInSamples() << " in and " << d->getOutputLatencyInSamples() << " out\n";
        if (d->getCurrentSampleRate() != rate || d->getCurrentBufferSizeSamples() != blockSize)
            return "it chose another rate or block size";
        return {};
    }

    void load (int busyTracks)
    {
        bl::registerBuiltInPlugins (engine);
        edit = bl::createBindableEdit (engine);
        binder = std::make_unique<bl::EditBinder> (*edit);
        {
            juce::WavAudioFormat wav;
            std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (code.getFile()), rate, 1, 24, {}, 0));
            juce::AudioBuffer<float> a (1, (int) rate * 60);
            for (int i = 0; i < a.getNumSamples(); ++i)
                a.setSample (0, i, (float) (i % devicePeriod + 1) * deviceStep);
            w->writeFromAudioSampleBuffer (a, 0, a.getNumSamples());
        }
        for (const char* l : { "click off", "countin 0", "track.add audio Guide" })
            run (l);
        const auto asset = import ("Guide", code.getFile());
        run ("track.add audio Vox");
        run ("track.input Vox " + juce::String (fromEnvironment ("BL_DEVICE_IN", 1)));
        run ("mute Vox"); // or what's heard would go round again
        run ("arm Vox");
        if (busyTracks > 0)
        {
            run ("track.add audio Quiet");
            const auto quiet = import ("Quiet", Stage::sounds().quiet.getFile());
            for (int t = 1; t < busyTracks; ++t)
            {
                const auto name = "T" + juce::String (t);
                run ("track.add audio " + name);
                run ("clip.add " + name + " " + quiet + " 0s 60s");
                run ("insert.add " + name + " compressor");
                run ("insert.add " + name + " gate");
            }
        }
        binder->rebuild (*song, [this] (const juce::String& id) { return fileOf (id); });
        edit->dispatchPendingUpdatesSynchronously();
        rec = std::make_unique<bl::Recorder> (*edit, *binder);
        transport = std::make_unique<bl::Transport> (*edit, *rec);
        transport->onLost = [this] (const juce::String& why) { lost = why; };
        rec->onRecorded = [this] (rust::Box<bl::Capture> c)
        {
            try { song->add_capture (std::move (c)); }
            catch (const std::exception& e) { refused = juce::String::fromUTF8 (e.what()); }
        };
        wait (200);
    }

    ~OnDevice()
    {
        if (transport != nullptr)
            transport->stop();
        if (rec != nullptr)
            rec->flush();
        transport = nullptr;
        rec = nullptr;
        binder = nullptr;
        edit = nullptr;
        // The interface as it was: other programs share its rate.
        if (auto* d = device(); d != nullptr && rateBefore > 0 && d->getCurrentSampleRate() != rateBefore)
        {
            auto s = devices().deviceManager.getAudioDeviceSetup();
            s.sampleRate = rateBefore;
            devices().deviceManager.setAudioDeviceSetup (s, true);
            d = device();
            std::cout << "  back at " << (d != nullptr ? d->getCurrentSampleRate() : 0.0) << " Hz, from " << rateBefore << "\n";
        }
        devices().deviceManager.closeAudioDevice();
        song->close_session();
        dir.deleteRecursively();
    }

    void run (const juce::String& line)  { song->run_command (bl::toRust (line), 0); }
    juce::String import (const char* track, const juce::File& f)
    {
        return bl::toJuce (song->import_audio (song->nodes()[(size_t) nodeIndex (*song, track)].id, bl::toRust (f.getFullPathName()), 0).asset);
    }
    juce::File fileOf (const juce::String& id)  { return juce::File (bl::toJuce (song->playable_path (bl::toRust (id)))); }

    void wait (int ms, const std::function<void()>& each = {})
    {
        for (const auto until = nowMs() + ms; nowMs() < until;)
        {
            juce::MessageManager::getInstance()->runDispatchLoopUntil (10);
            if (transport != nullptr)
                transport->poll (rate);
            if (each)
                each();
        }
    }
};

/** Open and loaded, or the test has failed and said why. */
bool ready (OnDevice& s, int blockSize, int busyTracks)
{
    if (const auto why = s.open (blockSize); why.isNotEmpty())
    {
        std::cerr << "  " << wantedDevice() << ": " << why << "\n";
        CHECK (false); // the device opens as asked
        return false;
    }
    s.load (busyTracks);
    return true;
}
} // namespace

static void aTakeLinesUp (int blockSize)
{
    OnDevice s;
    if (! ready (s, blockSize, 0))
        return;
    CHECK (s.transport->record (*s.song, s.song->record_onto ("", {}).nodes).isEmpty());
    s.wait (10000);
    CHECK (s.rec->isRecording());
    s.transport->stop();
    s.rec->flush();
    CHECK (s.lost.isEmpty());
    CHECK (s.refused.isEmpty());

    const auto vox = (uint32_t) nodeIndex (*s.song, "Vox");
    const auto clips = s.song->clips();
    const auto clip = std::find_if (clips.begin(), clips.end(), [&] (const auto& c) { return c.node == vox; });
    CHECK (clip != clips.end());
    if (clip == clips.end())
        return;
    juce::WavAudioFormat wav;
    std::unique_ptr<juce::AudioFormatReader> r (wav.createReaderFor (s.fileOf (bl::toJuce (clip->asset)).createInputStream().release(), true));
    CHECK (r != nullptr);
    if (r == nullptr)
        return;
    juce::AudioBuffer<float> a (1, (int) r->lengthInSamples);
    r->read (&a, 0, a.getNumSamples(), 0, true, false);

    // How far each sample is from where the song played it. Half a second in,
    // the song's start and any fade are past; the same goes for the end.
    std::map<int, int> late;
    int silent = 0;
    const auto to = juce::jmin ((int64_t) a.getNumSamples() - clip->offset, clip->length) - (int64_t) rate / 2;
    for (int64_t i = (int64_t) rate / 2; i < to; ++i)
    {
        const float x = a.getSample (0, (int) (clip->offset + i));
        if (x == 0.0f)
        {
            ++silent;
            continue;
        }
        int d = (int) ((clip->start + i) % devicePeriod) - (juce::roundToInt (x / deviceStep) - 1);
        if (d > devicePeriod / 2)
            d -= devicePeriod;
        if (d < -devicePeriod / 2)
            d += devicePeriod;
        ++late[d];
    }
    CHECK (to > (int64_t) rate * 8);
    const auto most = std::max_element (late.begin(), late.end(), [] (const auto& x, const auto& y) { return x.second < y.second; });
    std::cout << "  " << a.getNumSamples() << " samples recorded, " << silent << " silent";
    if (most != late.end())
        std::cout << "; " << most->second << " of them " << most->first << " samples late, " << late.size() << " different distances";
    std::cout << "\n";
    if (late.empty())
        std::cerr << "  nothing but silence came in: is this program (or the one that started it) allowed to use the microphone, and does this input hear that output?\n";
    CHECK (silent == 0);
    CHECK (late.size() == 1); // nothing lost, repeated or changed
    // The interface reports its converters' delay too, which a loop inside
    // it doesn't have: a take may come out early by that, never late.
    CHECK (most != late.end() && most->first <= 0 && -most->first <= 2 * (s.device()->getInputLatencyInSamples() + s.device()->getOutputLatencyInSamples()));
}

static void playsWithoutDropouts (int blockSize, int seconds)
{
    OnDevice s;
    if (! ready (s, blockSize, 32))
        return;
    s.run ("cycle.set --from 0s --to 50s");
    s.binder->apply (*s.song, [&] (const juce::String& id) { return s.fileOf (id); });
    s.edit->dispatchPendingUpdatesSynchronously();
    CHECK (s.transport->play (*s.song).isEmpty());
    s.wait (1000); // files open in the first moments
    bl::LoadReader reader (s.devices());
    (void) reader.read (true, nowMs());
    float worst = 0;
    double sum = 0;
    int readings = 0;
    juce::uint64 dropouts = 0;
    s.wait (seconds * 1000, [&]
    {
        if (const auto r = reader.read (true, nowMs()))
        {
            worst = juce::jmax (worst, r->worst);
            sum += r->load;
            ++readings;
            if (r->dropouts != dropouts)
                std::cout << "  " << (int) (r->dropouts - dropouts) << " dropouts, worst block " << r->worst << " of its time\n";
            dropouts = r->dropouts;
        }
    });
    std::cout << "  " << seconds << " s with 32 tracks and 62 plugins: " << (int) dropouts << " dropouts, load "
              << (readings > 0 ? sum / readings : 0.0) << ", hardest block " << worst << "\n";
    CHECK (s.lost.isEmpty());
    CHECK (s.transport->poll (rate).playing);
    CHECK (dropouts == 0);
}

void deviceTests()
{
    if (wantedDevice().isEmpty())
        return;
    for (const int size : { 64, 512 })
        run (("real device: a take at " + std::to_string (size) + " samples has every sample, in its place").c_str(), [size] { aTakeLinesUp (size); });
    run ("real device: a song plays at 64 samples without a dropout", []
    {
        playsWithoutDropouts (64, fromEnvironment ("BL_DEVICE_SECONDS", 60));
    });
}
