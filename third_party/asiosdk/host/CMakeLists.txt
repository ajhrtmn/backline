cmake_minimum_required(VERSION 3.15)

# ASIO SDK sample host, Windows\Linux only
project(hostsample LANGUAGES CXX)

add_executable(hostsample
    sample/hostsample.cpp
    asioconvertsamples.cpp
    asioconvertsamples.h
    ginclude.h
)

target_link_libraries(hostsample
    PRIVATE
        asiocommon
)

target_include_directories(hostsample 
    PRIVATE
        ..
)

if(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    target_sources(hostsample
        PRIVATE
            pc/asiolist.cpp
            pc/asiolist.h
            asiodrivers.cpp
            asiodrivers.h
    )

    target_compile_definitions(hostsample PRIVATE
        WIN32
        _CONSOLE
        _CRT_SECURE_NO_DEPRECATE
        $<$<CONFIG:Debug>:_DEBUG>
        $<$<NOT:$<CONFIG:Debug>>:NDEBUG>
    )

    # Multi-byte character set (CharacterSet="2"): no UNICODE/_UNICODE defines

    if(MSVC)
        target_compile_options(hostsample PRIVATE /W4)
    endif()

    target_link_libraries(hostsample PRIVATE winmm ole32 advapi32)
elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    target_link_libraries(hostsample
        PRIVATE
            asiocommon
            asiosample
    )

    target_sources(hostsample 
        PRIVATE 
            ../driver/asiosample/makesamp.cpp
    )
endif()
