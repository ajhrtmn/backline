# Backline — top-level build. GPL-3.0-or-later (the app binary is AGPLv3 because of JUCE 8; see ADR-0001).
cmake_minimum_required(VERSION 3.24)

if(APPLE)
    set(CMAKE_OSX_DEPLOYMENT_TARGET "12.0" CACHE STRING "Minimum macOS")
endif()

# Lets CI pick embedded (/Z7) debug info, which sccache and ccache can cache.
if(POLICY CMP0141)
    cmake_policy(SET CMP0141 NEW)
endif()

project(Backline VERSION 0.0.1 LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set_property(GLOBAL PROPERTY USE_FOLDERS ON)
include(cmake/FastBuild.cmake)

# Use the DLL C runtime in every config so C++ and the Rust static library
# (built by cc/cxx with /MD) agree.
if(MSVC)
    set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreadedDLL")
    add_compile_options(/utf-8)
    # /MP parallelises inside one MSBuild project; Ninja runs units in
    # parallel itself, and compiler caches can't handle /MP.
    if(CMAKE_GENERATOR MATCHES "Visual Studio")
        add_compile_options(/MP)
    endif()
endif()

option(BL_BUILD_TESTS "Build the C++ test runner" ON)

# ---------------------------------------------------------------- Rust core
add_subdirectory(third_party/corrosion EXCLUDE_FROM_ALL)
set(BL_CXX_HEADER_DIR "${CMAKE_BINARY_DIR}/generated")
corrosion_import_crate(MANIFEST_PATH Cargo.toml CRATES bl-bridge CRATE_TYPES staticlib)
corrosion_set_env_vars(bl_bridge "BL_CXX_HEADER_DIR=${BL_CXX_HEADER_DIR}")

# ---------------------------------------------------------------- JUCE + Tracktion
# JUCE builds its juceaide helper in a separate CMake run that inherits the
# compiler launcher (sccache on Windows CI) but not our embedded (/Z7) debug
# info. MSVC's shared /Zi PDB under sccache fails there with C1041, so the
# helper is compiled without the launcher. JUCE's modules are compiled into
# our own targets, which keep it.
if(MSVC)
    set(CMAKE_C_COMPILER_LAUNCHER "")
    set(CMAKE_CXX_COMPILER_LAUNCHER "")
endif()
add_subdirectory(third_party/tracktion_engine/modules/juce EXCLUDE_FROM_ALL)
if(MSVC)
    unset(CMAKE_C_COMPILER_LAUNCHER)
    unset(CMAKE_CXX_COMPILER_LAUNCHER)
endif()
add_subdirectory(third_party/tracktion_engine/modules EXCLUDE_FROM_ALL)
include(cmake/TracktionFixes.cmake)
bl_fix_tracktion_graph()

# ---------------------------------------------------------------- design tokens
include(cmake/GenerateTokens.cmake)
bl_generate_tokens("${CMAKE_SOURCE_DIR}/design/tokens.json" "${BL_CXX_HEADER_DIR}/bl/Tokens.h")

juce_add_binary_data(BacklineFonts
    HEADER_NAME BacklineFonts.h
    NAMESPACE BacklineFonts
    SOURCES
        design/fonts/inter-400.ttf
        design/fonts/inter-600.ttf
        design/fonts/jetbrains-mono-400.ttf
        design/fonts/cinzel-600.ttf)

add_subdirectory(engine)
add_subdirectory(app)

if(BL_BUILD_TESTS)
    enable_testing()
    add_subdirectory(tests/cpp)
endif()
