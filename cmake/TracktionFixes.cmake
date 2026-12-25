# Tracktion is a submodule at a released commit, which we don't edit. What has
# to be different in it is changed here, in copies that are compiled instead.
# If Tracktion's own text changes, this stops the build: look whether the fix
# is still needed.

# Compile `source` of a module with `was` in its file `part` turned into `now`.
# Several fixes can go into one part, and several parts into one source.
function(bl_fix_tracktion module source part was now)
    set(from "${CMAKE_SOURCE_DIR}/third_party/tracktion_engine/modules/${module}")
    set(out "${CMAKE_BINARY_DIR}/generated/tracktion")
    get_filename_component(name "${part}" NAME)
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${from}/${source}" "${from}/${part}")

    get_property(fixed GLOBAL PROPERTY BL_TRACKTION_FIXED)
    set(part_from "${from}/${part}")
    if(part IN_LIST fixed)
        set(part_from "${out}/${name}.new")
    endif()
    file(READ "${part_from}" text)
    string(REPLACE "\r\n" "\n" text "${text}")
    string(FIND "${text}" "${was}" first)
    string(FIND "${text}" "${was}" last REVERSE)
    if(first EQUAL -1 OR NOT first EQUAL last)
        message(FATAL_ERROR "Tracktion's ${part} has changed: see cmake/TracktionFixes.cmake")
    endif()
    string(REPLACE "${was}" "${now}" text "${text}")
    file(WRITE "${out}/${name}.new" "${text}")
    configure_file("${out}/${name}.new" "${out}/${name}" COPYONLY)

    if(part IN_LIST fixed)
        return()
    endif()
    set_property(GLOBAL APPEND PROPERTY BL_TRACKTION_FIXED "${part}")
    if(source IN_LIST fixed)
        file(READ "${out}/${source}.new" text)
        string(REPLACE "\"${from}/${part}\"" "\"${out}/${name}\"" text "${text}")
        file(WRITE "${out}/${source}.new" "${text}")
        configure_file("${out}/${source}.new" "${out}/${source}" COPYONLY)
        return()
    endif()
    set_property(GLOBAL APPEND PROPERTY BL_TRACKTION_FIXED "${source}")

    # The module's source, with everything else from where it is.
    file(READ "${from}/${source}" text)
    string(FIND "${text}" "\"${part}\"" at)
    if(at EQUAL -1)
        message(FATAL_ERROR "Tracktion's ${source} has changed: see cmake/TracktionFixes.cmake")
    endif()
    string(REPLACE "#include \"" "#include \"${from}/" text "${text}")
    # This one is found from the modules' folder, not from the source's.
    string(REPLACE "#include \"${from}/3rd_party/" "#include \"3rd_party/" text "${text}")
    string(REPLACE "\"${from}/${part}\"" "\"${out}/${name}\"" text "${text}")
    file(WRITE "${out}/${source}.new" "${text}")
    configure_file("${out}/${source}.new" "${out}/${source}" COPYONLY)

    get_target_property(sources ${module} INTERFACE_SOURCES)
    set(ours ${sources})
    string(REPLACE "." "\\." pattern "${source}")
    list(TRANSFORM ours REPLACE "^.*/${pattern}$" "${out}/${source}")
    if(ours STREQUAL sources)
        message(FATAL_ERROR "Tracktion's ${module} isn't built from ${source}: see cmake/TracktionFixes.cmake")
    endif()
    set_target_properties(${module} PROPERTIES INTERFACE_SOURCES "${ours}")
endfunction()

# Every new graph took the lock the audio thread needs, only to find that its
# threads were there already. A block that came just then was silent (about one
# graph in 170 with blocks of 64), and missing from what was being recorded.
bl_fix_tracktion(tracktion_graph tracktion_graph.cpp
    "tracktion_graph/tracktion_LockFreeMultiThreadedNodePlayer.cpp"
    "{\n    createThreads();\n\n    sampleRate.store"
    "{\n    if (lastGraphPosted == nullptr) // Backline: else they are there\n        createThreads();\n\n    sampleRate.store")

# An app that says itself what its inputs are (engine/src/Inputs.h) got another
# way of reading files with it, which plays a mono file on the left only.
bl_fix_tracktion(tracktion_engine tracktion_engine_audio_files.cpp
    "audio_files/tracktion_AudioFileCache.cpp"
    "if (cache.engine.getEngineBehaviour().isDescriptionOfWaveDevicesSupported())"
    "if (false) // Backline: files are read the usual way")

# "Go here" and "play" are posted one after the other. When a block came just
# between them, the song started one block late: its first 5 ms were neither
# heard nor recorded. Now it starts where it stood, in the block it starts in.
bl_fix_tracktion(tracktion_engine tracktion_engine_playback.cpp
    "playback/tracktion_EditPlaybackContext.cpp"
    "            playHead.play();
    }

    void updateReferenceSampleRange (int numSamples)
    {
        if (speedCompensation != 0.0)
            numSamples = juce::roundToInt (numSamples * (1.0 + (speedCompensation * 0.01)));

        double sampleDuration = static_cast<double> (numSamples);

        if (blockLengthScaleFactor != 1.0)
            sampleDuration *= blockLengthScaleFactor;

        referenceStreamRange = juce::Range<double>::withStartAndLength (referenceStreamRange.getEnd(), sampleDuration);
        playHead.setReferenceSampleRange (getReferenceSampleRange());
"
    "        {
            startFrom = playHead.getPosition(); // Backline: as of the block that starts
            playHead.play();
        }
    }

    std::optional<int64_t> startFrom;

    void updateReferenceSampleRange (int numSamples)
    {
        if (speedCompensation != 0.0)
            numSamples = juce::roundToInt (numSamples * (1.0 + (speedCompensation * 0.01)));

        double sampleDuration = static_cast<double> (numSamples);

        if (blockLengthScaleFactor != 1.0)
            sampleDuration *= blockLengthScaleFactor;

        referenceStreamRange = juce::Range<double>::withStartAndLength (referenceStreamRange.getEnd(), sampleDuration);
        playHead.setReferenceSampleRange (getReferenceSampleRange());

        if (startFrom)
            playHead.overridePosition (*std::exchange (startFrom, std::nullopt));

")

# Automation for the settings of Tracktion's effects that have none. The
# parameters are ours (engine/src/GainPlugin.cpp, addMissingAutomation), after
# the plugin's own; here the sound reads them. Without them it's as before.
set(bl_now "const auto now = [this] (int i, float v) { const auto p = getAutomatableParameter (i); return p != nullptr ? p->getCurrentValue() : v; }; // Backline
")

# The chorus is as long inside as its depth can get, whatever it is now, so
# that a new depth doesn't jump, and nothing is made while it plays.
bl_fix_tracktion(tracktion_engine tracktion_engine_plugins.cpp
    "plugins/effects/tracktion_Chorus.cpp"
    "auto maxLengthMs = 1 + juce::roundToInt (delayMs + depthMs);"
    "auto maxLengthMs = 1 + juce::roundToInt (delayMs + juce::jmax (20.0f, depthMs.get())); // Backline")
bl_fix_tracktion(tracktion_engine tracktion_engine_plugins.cpp
    "plugins/effects/tracktion_Chorus.cpp"
    "    SCOPED_REALTIME_CHECK

    float ph = 0.0f;"
    "    SCOPED_REALTIME_CHECK

    ${bl_now}    const float depthMs = now (0, this->depthMs), speedHz = now (1, this->speedHz), width = now (2, this->width), mixProportion = now (3, this->mixProportion);

    float ph = 0.0f;")
bl_fix_tracktion(tracktion_engine tracktion_engine_plugins.cpp
    "plugins/effects/tracktion_Chorus.cpp"
    "    const int maxLengthMs = 1 + juce::roundToInt (delayMs + depthMs);"
    "    const int maxLengthMs = 1 + juce::roundToInt (delayMs + juce::jmax (20.0f, depthMs)); // Backline")

bl_fix_tracktion(tracktion_engine tracktion_engine_plugins.cpp
    "plugins/effects/tracktion_Phaser.cpp"
    "    const double range = pow (2.0, (double) depth);"
    "    ${bl_now}    const float depth = now (0, this->depth), rate = now (1, this->rate), feedbackGain = now (2, this->feedbackGain);

    const double range = pow (2.0, (double) depth);")

bl_fix_tracktion(tracktion_engine tracktion_engine_plugins.cpp
    "plugins/effects/tracktion_Equaliser.cpp"
    "        if (phaseInvert)
            fc"
    "        const auto invert = getAutomatableParameter (12); // Backline
        if (invert != nullptr ? invert->getCurrentValue() >= 0.5f : phaseInvert.get())
            fc")

# The delay's time glides from one length to the next within a block, as a
# tape would, where it jumped. Its buffer is as long as the time can get; the
# length it had last is kept in the cell after it.
bl_fix_tracktion(tracktion_engine tracktion_engine_plugins.cpp
    "plugins/effects/tracktion_Delay.cpp"
    "    const int lengthInSamples = (int) (lengthMs * info.sampleRate / 1000.0);
    delayBuffer.ensureMaxBufferSize (lengthInSamples);"
    "    const int lengthInSamples = (int) (juce::jmax (2000, lengthMs.get()) * info.sampleRate / 1000.0); // Backline
    delayBuffer.ensureMaxBufferSize (lengthInSamples + 1);")
bl_fix_tracktion(tracktion_engine tracktion_engine_plugins.cpp
    "plugins/effects/tracktion_Delay.cpp"
    "    const int lengthInSamples = (int) (lengthMs * sampleRate / 1000.0);
    delayBuffer.ensureMaxBufferSize (lengthInSamples);

    const int offset = delayBuffer.bufferPos;
"
    "    ${bl_now}    const int most = (int) (juce::jmax (2000, lengthMs.get()) * sampleRate / 1000.0);
    delayBuffer.ensureMaxBufferSize (most + 1);
    const int lengthInSamples = juce::jlimit (1, most, (int) (now (2, (float) lengthMs.get()) * sampleRate / 1000.0));
    float& last = ((float*) delayBuffer.buffers[0].getData())[most];
    const float lengthWas = last >= 1.0f ? last : (float) lengthInSamples;
    last = (float) lengthInSamples;

    const int offset = delayBuffer.bufferPos;
")
bl_fix_tracktion(tracktion_engine tracktion_engine_plugins.cpp
    "plugins/effects/tracktion_Delay.cpp"
    "            float* const b = buf + ((i + offset) % lengthInSamples);

            float in = d[i];
            d[i] = wetDry.gain2 * in + wetDry.gain1 * *b;
            in += *b * feedbackGain;"
    "            const int at = (i + offset) % most;
            float* const b = buf + at;
            float was;

            if (lengthWas == (float) lengthInSamples)
            {
                was = buf[(at + most - lengthInSamples) % most];
            }
            else
            {
                const float back = lengthWas + ((float) lengthInSamples - lengthWas) * (float) (i + 1) / (float) fc.bufferNumSamples;
                const int whole = (int) back;
                const float part = back - (float) whole;
                was = buf[(at + most - whole) % most] * (1.0f - part)
                    + buf[(at + most - juce::jmin (most - 1, whole + 1)) % most] * part;
            }

            float in = d[i];
            d[i] = wetDry.gain2 * in + wetDry.gain1 * was;
            in += was * feedbackGain;")
bl_fix_tracktion(tracktion_engine tracktion_engine_plugins.cpp
    "plugins/effects/tracktion_Delay.cpp"
    "delayBuffer.bufferPos = (delayBuffer.bufferPos + fc.bufferNumSamples) % lengthInSamples;"
    "delayBuffer.bufferPos = (delayBuffer.bufferPos + fc.bufferNumSamples) % most;")

# Asked to begin its CPU statistics again, it did so at the start of the next
# block, and the block that was running by then was in neither count: most
# likely the longest one. It's now the first of the new count.
bl_fix_tracktion(tracktion_engine tracktion_engine_playback.cpp
    "playback/tracktion_DeviceManager.cpp"
    "        if (clearStatsFlag.exchange (false))
            performanceMeasurement.getStatisticsAndReset();
"
    "        performanceMeasurement.getStatisticsAndReset(); // Backline: this block's own; added up below
")
bl_fix_tracktion(tracktion_engine tracktion_engine_playback.cpp
    "playback/tracktion_DeviceManager.cpp"
    "    performanceStats.store (performanceMeasurement.getStatistics());"
    "    const auto own = performanceMeasurement.getStatistics();
    auto all = clearStatsFlag.exchange (false) ? PerformanceMeasurement::Statistics() : performanceStats.load();
    all.addResult (own.totalSeconds, own.totalCycles);
    performanceStats.store (all);")
