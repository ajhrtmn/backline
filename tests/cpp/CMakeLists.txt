add_executable(BacklineTests TestMain.cpp KeepsPlaying.cpp TempoMap.cpp Following.cpp Taking.cpp
    Exporting.cpp Comping.cpp Automating.cpp Writing.cpp Usage.cpp Blending.cpp Cutting.cpp Patching.cpp
    Bouncing.cpp OurEngine.cpp Sections.cpp KeptStates.cpp Alternates.cpp Hearing.cpp Guarding.cpp Device.cpp
    Troubles.cpp)
target_link_libraries(BacklineTests PRIVATE backline_engine)
# JUCE and Tracktion headers compiled once, not on every test edit.
target_precompile_headers(BacklineTests PRIVATE "${CMAKE_SOURCE_DIR}/engine/src/EnginePch.h")
target_compile_definitions(BacklineTests PRIVATE BL_GOLDEN_DIR="${CMAKE_SOURCE_DIR}/tests/golden")
add_test(NAME BacklineTests COMMAND BacklineTests)
