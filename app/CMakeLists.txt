juce_add_gui_app(Backline
    PRODUCT_NAME "Backline"
    COMPANY_NAME "Backline"
    BUNDLE_ID "org.backline.app"
    VERSION "${PROJECT_VERSION}"
    NEEDS_CURL FALSE
    NEEDS_WEB_BROWSER FALSE
    MICROPHONE_PERMISSION_ENABLED TRUE
    MICROPHONE_PERMISSION_TEXT "Backline records audio from your inputs.")

target_sources(Backline PRIVATE
    src/Main.cpp
    src/BacklineApplication.h
    src/Folders.h
    src/SmokeTest.h
    src/SmokeTest.cpp
    src/Tour.cpp
    src/CanvasWindow.h
    src/BacklineLookAndFeel.h
    src/BacklineLookAndFeel.cpp
    src/MainComponent.h
    src/MainComponent.cpp
    src/ArrangeView.h
    src/ArrangeView.cpp
    src/DiagnosticsPanel.h
    src/DiagnosticsPanel.cpp
    src/CommandBar.h
    src/CommandBar.cpp
    src/ActionOverlay.h
    src/ActionOverlay.cpp
    src/VersionsPanel.h
    src/VersionsPanel.cpp
    src/CanvasComponent.h
    src/CanvasComponent.cpp)

target_link_libraries(Backline PRIVATE backline_engine BacklineFonts)
# JUCE and Tracktion headers compiled once, not in every .cpp.
target_precompile_headers(Backline PRIVATE "${CMAKE_SOURCE_DIR}/engine/src/EnginePch.h")

if(MSVC)
    target_compile_options(Backline PRIVATE /W4)
endif()
