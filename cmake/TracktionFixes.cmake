# Tracktion is a submodule at a released commit, which we don't edit. What has
# to be different in it is changed here, in copies that are compiled instead.
# If Tracktion's own text changes, this stops the build: look whether the fix
# is still needed.

# Compile `source` of a module with `was` in its file `part` turned into `now`.
function(bl_fix_tracktion module source part was now)
    set(from "${CMAKE_SOURCE_DIR}/third_party/tracktion_engine/modules/${module}")
    set(out "${CMAKE_BINARY_DIR}/generated/tracktion")
    get_filename_component(name "${part}" NAME)
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${from}/${source}" "${from}/${part}")

    file(READ "${from}/${part}" text)
    string(REPLACE "\r\n" "\n" text "${text}")
    string(FIND "${text}" "${was}" first)
    string(FIND "${text}" "${was}" last REVERSE)
    if(first EQUAL -1 OR NOT first EQUAL last)
        message(FATAL_ERROR "Tracktion's ${part} has changed: see cmake/TracktionFixes.cmake")
    endif()
    string(REPLACE "${was}" "${now}" text "${text}")
    file(WRITE "${out}/${name}.new" "${text}")
    configure_file("${out}/${name}.new" "${out}/${name}" COPYONLY)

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
