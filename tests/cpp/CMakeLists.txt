add_executable(BacklineTests TestMain.cpp)
target_link_libraries(BacklineTests PRIVATE backline_engine)
target_compile_definitions(BacklineTests PRIVATE BL_GOLDEN_DIR="${CMAKE_SOURCE_DIR}/tests/golden")
add_test(NAME BacklineTests COMMAND BacklineTests)
