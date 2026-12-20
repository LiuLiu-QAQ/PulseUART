cmake_minimum_required(VERSION 3.20)

project(SerialLogStudio VERSION 1.0.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
function(seriallog_common_options target_name)
    target_compile_definitions(
        ${target_name}
        PRIVATE UNICODE _UNICODE WIN32_LEAN_AND_MEAN NOMINMAX _WIN32_WINNT=0x0A00
    )
    target_compile_options(
        ${target_name}
        PRIVATE
            -Wall
            -Wextra
            -Wpedantic
            -finput-charset=UTF-8
            -fexec-charset=UTF-8
    )
endfunction()

add_library(logger_core STATIC src/logger_core.cpp)
target_compile_definitions(
    logger_core
    PUBLIC UNICODE _UNICODE WIN32_LEAN_AND_MEAN NOMINMAX _WIN32_WINNT=0x0A00
)
seriallog_common_options(logger_core)

add_library(serial_port STATIC src/serial_port.cpp)
target_link_libraries(serial_port PUBLIC logger_core setupapi advapi32)
seriallog_common_options(serial_port)

find_package(Threads REQUIRED)

find_program(WINDRES_EXECUTABLE windres REQUIRED)
set(RESOURCE_OBJECT "${CMAKE_CURRENT_BINARY_DIR}/app_resources.obj")
add_custom_command(
    OUTPUT "${RESOURCE_OBJECT}"
    COMMAND
        "${WINDRES_EXECUTABLE}" -O coff app.rc "${RESOURCE_OBJECT}"
    WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/resources"
    DEPENDS
        resources/app.rc
        resources/app.ico
        resources/app.manifest
        resources/resource.h
    COMMENT "Compiling application resources"
    VERBATIM
)
set_source_files_properties(
    "${RESOURCE_OBJECT}"
    PROPERTIES GENERATED TRUE EXTERNAL_OBJECT TRUE
)

# MinGW's GCC spec appends its own default-manifest.o to every non-shared
# link. Point that lookup at an empty object so the manifest embedded above is
# the only one in the executable.
set(MANIFEST_SHIM_DIR "${CMAKE_CURRENT_BINARY_DIR}/manifest_shim")
set(MANIFEST_SHIM_SOURCE "${MANIFEST_SHIM_DIR}/empty.c")
set(MANIFEST_SHIM_OBJECT "${MANIFEST_SHIM_DIR}/default-manifest.o")
file(MAKE_DIRECTORY "${MANIFEST_SHIM_DIR}")
file(WRITE "${MANIFEST_SHIM_SOURCE}" "/* intentionally empty */\n")
add_custom_command(
    OUTPUT "${MANIFEST_SHIM_OBJECT}"
    COMMAND
        "${CMAKE_CXX_COMPILER}" -c "${MANIFEST_SHIM_SOURCE}" -o
        "${MANIFEST_SHIM_OBJECT}"
    DEPENDS "${MANIFEST_SHIM_SOURCE}"
    COMMENT "Preparing manifest link shim"
    VERBATIM
)
add_custom_target(manifest_shim DEPENDS "${MANIFEST_SHIM_OBJECT}")

add_executable(
    SerialLogStudio
    WIN32
    src/main.cpp
    "${RESOURCE_OBJECT}"
)
add_dependencies(SerialLogStudio manifest_shim)
target_link_libraries(
    SerialLogStudio
    PRIVATE
        logger_core
        serial_port
        Threads::Threads
        comctl32
        shell32
        ole32
        uuid
        gdiplus
        dwmapi
        uxtheme
        gdi32
        user32
)
target_link_options(
    SerialLogStudio
    PRIVATE
        -Bmanifest_shim
        -static
        -static-libgcc
        -static-libstdc++
        -municode
        -s
)
seriallog_common_options(SerialLogStudio)

enable_testing()
add_executable(logger_core_tests tests/test_core.cpp)
target_link_libraries(logger_core_tests PRIVATE logger_core)
target_link_options(logger_core_tests PRIVATE -static -static-libgcc -static-libstdc++)
seriallog_common_options(logger_core_tests)
add_test(NAME logger_core_tests COMMAND logger_core_tests)

add_executable(serial_port_tests tests/test_serial.cpp)
target_link_libraries(serial_port_tests PRIVATE serial_port)
target_link_options(serial_port_tests PRIVATE -static -static-libgcc -static-libstdc++)
seriallog_common_options(serial_port_tests)
add_test(NAME serial_port_tests COMMAND serial_port_tests)
