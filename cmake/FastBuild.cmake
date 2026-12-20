# Faster local and CI builds: ccache for C and C++, mold as the linker on
# Linux. Each is used only if it is installed; nothing changes otherwise.
# Turn either off with -DBL_USE_CCACHE=OFF or -DBL_USE_MOLD=OFF.
# Include it after project() and before any target.

option(BL_USE_CCACHE "Compile C and C++ through ccache when it is installed" ON)
option(BL_USE_MOLD "Link with mold on Linux when it is installed" ON)

if(BL_USE_CCACHE AND NOT CMAKE_CXX_COMPILER_LAUNCHER)
    find_program(BL_CCACHE ccache)
    if(BL_CCACHE)
        # The precompiled header and JUCE's __DATE__/__TIME__ would otherwise
        # make every unit a miss. base_dir and hash_dir=false let any build
        # folder or checkout under it (a fresh build/, a CI runner) share
        # hits: debug builds would otherwise key on the build folder's path.
        if(DEFINED ENV{HOME})
            set(_bl_base "$ENV{HOME}")
        else()
            set(_bl_base "${CMAKE_SOURCE_DIR}")
        endif()
        set(_bl_ccache "${BL_CCACHE}"
            "sloppiness=pch_defines,time_macros,include_file_mtime,include_file_ctime"
            "base_dir=${_bl_base}" "hash_dir=false")
        set(CMAKE_C_COMPILER_LAUNCHER ${_bl_ccache})
        set(CMAKE_CXX_COMPILER_LAUNCHER ${_bl_ccache})
        message(STATUS "Backline: compiling through ccache (${BL_CCACHE})")
    endif()
endif()

if(BL_USE_MOLD AND CMAKE_SYSTEM_NAME STREQUAL "Linux")
    find_program(BL_MOLD mold)
    if(BL_MOLD)
        if(CMAKE_VERSION VERSION_GREATER_EQUAL 3.29)
            set(CMAKE_LINKER_TYPE MOLD)
        else()
            add_link_options(-fuse-ld=mold)
        endif()
        message(STATUS "Backline: linking with mold (${BL_MOLD})")
    endif()
endif()
