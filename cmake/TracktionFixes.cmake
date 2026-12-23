# Tracktion is a submodule at a released commit, which we don't edit. What has
# to be different in it is changed here, in a copy that is compiled instead.
# If Tracktion's own text changes, this stops the build: look whether the fix
# is still needed.

# Every new graph took the lock the audio thread needs, only to find that its
# threads were there already. A block that came just then was silent (about one
# graph in 170 with blocks of 64), and missing from what was being recorded.
function(bl_fix_tracktion_graph)
    set(module "${CMAKE_SOURCE_DIR}/third_party/tracktion_engine/modules/tracktion_graph")
    set(player "${module}/tracktion_graph/tracktion_LockFreeMultiThreadedNodePlayer.cpp")
    set(out "${CMAKE_BINARY_DIR}/generated/tracktion")
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${module}/tracktion_graph.cpp" "${player}")

    file(READ "${player}" text)
    set(was "{\n    createThreads();\n\n    sampleRate.store")
    set(now "{\n    if (lastGraphPosted == nullptr) // Backline: else they are there\n        createThreads();\n\n    sampleRate.store")
    string(REPLACE "\r\n" "\n" text "${text}")
    string(REPLACE "${was}" "${now}" fixed "${text}")
    if(fixed STREQUAL text)
        message(FATAL_ERROR "Tracktion's graph player has changed: see cmake/TracktionFixes.cmake")
    endif()
    file(WRITE "${out}/LockFreePlayer.cpp.new" "${fixed}")
    configure_file("${out}/LockFreePlayer.cpp.new" "${out}/LockFreePlayer.cpp" COPYONLY)

    # The module's one source, with everything else from where it is.
    file(READ "${module}/tracktion_graph.cpp" text)
    set(theirs "\"tracktion_graph/tracktion_LockFreeMultiThreadedNodePlayer.cpp\"")
    string(FIND "${text}" "${theirs}" at)
    if(at EQUAL -1)
        message(FATAL_ERROR "Tracktion's graph module has changed: see cmake/TracktionFixes.cmake")
    endif()
    string(REPLACE "#include \"" "#include \"${module}/" text "${text}")
    string(REPLACE "\"${module}/tracktion_graph/tracktion_LockFreeMultiThreadedNodePlayer.cpp\"" "\"${out}/LockFreePlayer.cpp\"" text "${text}")
    file(WRITE "${out}/tracktion_graph.cpp.new" "${text}")
    configure_file("${out}/tracktion_graph.cpp.new" "${out}/tracktion_graph.cpp" COPYONLY)

    get_target_property(sources tracktion_graph INTERFACE_SOURCES)
    set(ours ${sources})
    list(TRANSFORM ours REPLACE "^.*/tracktion_graph\\.cpp$" "${out}/tracktion_graph.cpp")
    if(ours STREQUAL sources)
        message(FATAL_ERROR "Tracktion's graph module isn't built from tracktion_graph.cpp: see cmake/TracktionFixes.cmake")
    endif()
    set_target_properties(tracktion_graph PROPERTIES INTERFACE_SOURCES "${ours}")
endfunction()
