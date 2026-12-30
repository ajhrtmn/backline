# Two static libraries, so the slow part builds once and stays built:
# - bl_thirdparty: JUCE, Tracktion Engine and Airwindows (their module
#   sources). Only their own settings reach it, so changing Backline (its
#   version, its flags, any of its files) never recompiles them.
# - backline_engine: Backline's engine layer and the Rust bridge, on top.
#   Its files, the tests and the app use EnginePch.h as a precompiled
#   header, so they don't each re-read JUCE and Tracktion.

# PluginCalls is what the marks put into Tracktion call (TracktionFixes.cmake).
add_library(bl_thirdparty STATIC src/ThirdParty.cpp src/PluginCalls.h src/PluginCalls.cpp)

add_library(backline_engine STATIC
    src/EnginePch.h
    src/BacklineEngine.h
    src/EditBinder.h
    src/EditBinder.cpp
    src/MonoPlugin.h
    src/MonoPlugin.cpp
    src/GuardPlugin.h
    src/GuardPlugin.cpp
    src/DeviceEnd.h
    src/DeviceEnd.cpp
    src/DeviceKeeper.h
    src/DeviceKeeper.cpp
    src/Microphone.h
    $<IF:$<PLATFORM_ID:Darwin>,src/Microphone.mm,src/Microphone.cpp>
    src/GainPlugin.h
    src/GainPlugin.cpp
    src/SeamPlugin.h
    src/SeamPlugin.cpp
    src/ClipGainPlugin.h
    src/ClipGainPlugin.cpp
    src/MeterPlugin.h
    src/MeterPlugin.cpp
    src/PreviewPlugin.h
    src/PreviewPlugin.cpp
    src/DspPlugin.h
    src/DspPlugin.cpp
    src/InstrumentPlugin.h
    src/InstrumentPlugin.cpp
    src/MidiInputs.h
    src/MidiInputs.cpp
    src/MatchPlugin.h
    src/MatchPlugin.cpp
    src/BuiltInPlugins.h
    src/BuiltInPlugins.cpp
    src/Inputs.h
    src/Inputs.cpp
    src/Cycle.h
    src/Cycle.cpp
    src/Recorder.h
    src/Recorder.cpp
    src/Transport.h
    src/Transport.cpp
    src/SongExport.h
    src/SongExport.cpp
    src/SongHearing.h
    src/SongHearing.cpp
    src/SongPrint.h
    src/SongPrint.cpp
    src/KeptStates.h
    src/KeptStates.cpp
    src/SongRender.h
    src/SongRender.cpp
    src/RealtimeGuard.h
    src/RealtimeGuard.cpp
    src/Usage.h
    src/Usage.cpp
    src/PluginWatch.h
    src/PluginWatch.cpp
    $<$<PLATFORM_ID:Darwin>:src/PluginWatch.mm>
    src/CrashReporter.h
    src/CrashReporter.cpp
    src/SessionState.h
    src/DevNotes.h
    src/DevNotes.cpp
    src/SessionState.cpp)

target_include_directories(backline_engine PUBLIC src "${BL_CXX_HEADER_DIR}")
if(WIN32)
    target_include_directories(bl_thirdparty PUBLIC "${CMAKE_SOURCE_DIR}/third_party/asiosdk/common")
endif()

target_compile_definitions(bl_thirdparty PUBLIC
    JUCE_GLOBAL_MODULE_SETTINGS_INCLUDED=1
    JUCE_PLUGINHOST_VST3=1
    $<$<PLATFORM_ID:Darwin>:JUCE_PLUGINHOST_AU=1>
    # ASIO: Steinberg's SDK under its GPLv3 option (third_party/asiosdk).
    $<$<PLATFORM_ID:Windows>:JUCE_ASIO=1>
    JUCE_USE_CURL=0
    JUCE_WEB_BROWSER=0
    JUCE_STRICT_REFCOUNTEDPOINTER=1
    JUCE_MODAL_LOOPS_PERMITTED=1
    JUCE_DISPLAY_SPLASH_SCREEN=0
    JUCE_REPORT_APP_USAGE=0
    TRACKTION_ENABLE_TIMESTRETCH_SOUNDTOUCH=1
    # Airwindows' effects (MIT), as Tracktion wraps them (plan §2k).
    TRACKTION_AIR_WINDOWS=1
    # They use M_PI, which MSVC only defines when asked.
    $<$<PLATFORM_ID:Windows>:_USE_MATH_DEFINES>
    TRACKTION_LOG_DEVICES=0)

target_link_libraries(bl_thirdparty
    PRIVATE
        tracktion::tracktion_core
        tracktion::tracktion_engine
        tracktion::tracktion_graph
        juce::juce_audio_devices
        juce::juce_audio_processors
        juce::juce_audio_utils
        juce::juce_gui_extra
        juce::juce_opengl
    PUBLIC
        juce::juce_recommended_config_flags
        juce::juce_recommended_lto_flags)

# Consumers need the module headers and definitions without compiling the
# module sources again (JUCE's static-library pattern).
target_include_directories(bl_thirdparty INTERFACE
    $<TARGET_PROPERTY:bl_thirdparty,INCLUDE_DIRECTORIES>)
target_compile_definitions(bl_thirdparty INTERFACE
    $<TARGET_PROPERTY:bl_thirdparty,COMPILE_DEFINITIONS>)

target_compile_definitions(backline_engine PUBLIC
    $<$<CONFIG:Debug,RelWithDebInfo>:BL_RT_GUARD=1>
    BL_VERSION="${PROJECT_VERSION}")

target_link_libraries(backline_engine PUBLIC bl_thirdparty bl_bridge)
if(APPLE)
    # Its precompiled header is C++, and this is Objective-C++.
    set_source_files_properties(src/Microphone.mm src/PluginWatch.mm PROPERTIES SKIP_PRECOMPILE_HEADERS ON)
    target_link_libraries(backline_engine PUBLIC "-framework AVFoundation" "-framework AppKit")
endif()
# JUCE and Tracktion headers compiled once for the engine's files.
target_precompile_headers(backline_engine PRIVATE src/EnginePch.h)

foreach(t bl_thirdparty backline_engine)
    set_target_properties(${t} PROPERTIES
        POSITION_INDEPENDENT_CODE TRUE
        VISIBILITY_INLINES_HIDDEN TRUE
        C_VISIBILITY_PRESET hidden
        CXX_VISIBILITY_PRESET hidden)
    if(APPLE)
        target_compile_options(${t} PRIVATE -fno-aligned-allocation)
    endif()
    # GCC 14+ rejects a template in Tracktion's bundled nanorange that is
    # never instantiated; older GCC, Clang and MSVC accept it.
    if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU" AND CMAKE_CXX_COMPILER_VERSION VERSION_GREATER_EQUAL 14)
        target_compile_options(${t} PRIVATE -Wno-template-body)
    endif()
endforeach()
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    target_link_libraries(bl_thirdparty PUBLIC atomic)
endif()

# The generated bridge header must exist before any C++ compiles.
add_dependencies(backline_engine cargo-build_bl_bridge)

# Rust's getrandom (used by Loro) needs BCrypt on Windows.
if(WIN32)
    target_link_libraries(backline_engine PUBLIC bcrypt psapi)
endif()
