cmake_minimum_required(VERSION 3.15)

# ASIO SDK common
add_library(asiocommon STATIC
    asio.cpp
    asio.h
    asiodrvr.h
    asiosys.h
)

target_include_directories(asiocommon 
    PUBLIC
        ..
)

# Build asiocommon with -fPIC for use in shared libraries
set_target_properties(asiocommon
    PROPERTIES
        POSITION_INDEPENDENT_CODE ON
)

if(MSVC)
    target_compile_options(asiocommon PRIVATE /W4)
endif()

if(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    target_sources (asiocommon
        PRIVATE
            combase.cpp
            combase.h
            dllentry.cpp
            register.cpp
            iasiodrv.h
    )
endif()
