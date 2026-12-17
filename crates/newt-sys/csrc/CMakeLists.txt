cmake_minimum_required(VERSION 3.18)
project(newt_ffi C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

if (NOT DEFINED NEWT_SRC_DIR OR NOT EXISTS "${NEWT_SRC_DIR}/CMakeLists.txt")
    message(FATAL_ERROR "NEWT_SRC_DIR must point to the ../newt repository (got: '${NEWT_SRC_DIR}')")
endif()

set(CMAKE_RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin")
set(CMAKE_LIBRARY_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin")

# Keep build lean: we only need llama + ggml + common + non-TUI newt-core sources.
# LLAMA_HTTPLIB=OFF and LLAMA_OPENSSL=OFF avoid any external OpenSSL/libcurl dylib dependencies;
# HTTPS Hugging Face calls are handled in pure-Rust TLS inside newt-engine.
set(LLAMA_BUILD_COMMON   ON  CACHE BOOL "" FORCE)
set(LLAMA_BUILD_TESTS    OFF CACHE BOOL "" FORCE)
set(LLAMA_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(LLAMA_BUILD_SERVER   OFF CACHE BOOL "" FORCE)
set(LLAMA_BUILD_TOOLS    OFF CACHE BOOL "" FORCE)
set(LLAMA_HTTPLIB        OFF CACHE BOOL "" FORCE)
set(LLAMA_OPENSSL        OFF CACHE BOOL "" FORCE)
set(LLAMA_TOOLS_INSTALL  OFF CACHE BOOL "" FORCE)
set(LLAMA_TESTS_INSTALL  OFF CACHE BOOL "" FORCE)
set(LLAMA_ALL_WARNINGS   OFF CACHE BOOL "" FORCE)
set(GGML_ALL_WARNINGS    OFF CACHE BOOL "" FORCE)

if (GGML_BACKEND_DL)
    set(BUILD_SHARED_LIBS ON  CACHE BOOL "" FORCE)
    set(GGML_NATIVE       OFF CACHE BOOL "" FORCE)
else()
    set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
endif()

add_subdirectory("${NEWT_SRC_DIR}" newt_build EXCLUDE_FROM_ALL)

set(NEWT_TOOLS_DIR "${NEWT_SRC_DIR}/tools/newt")

add_library(newt_ffi SHARED
    newt_ffi.h
    newt_ffi.cpp
    "${NEWT_TOOLS_DIR}/newt-chat.cpp"
    "${NEWT_TOOLS_DIR}/newt-config.cpp"
    "${NEWT_TOOLS_DIR}/newt-gguf.cpp"
    "${NEWT_TOOLS_DIR}/newt-hardware.cpp"
    "${NEWT_TOOLS_DIR}/newt-models.cpp"
    "${NEWT_TOOLS_DIR}/newt-runner.cpp"
)

target_compile_definitions(newt_ffi PRIVATE NEWT_FFI_BUILD)
target_include_directories(newt_ffi
    PUBLIC  "${CMAKE_CURRENT_SOURCE_DIR}"
    PRIVATE "${NEWT_TOOLS_DIR}"
            "${NEWT_SRC_DIR}/include"
            "${NEWT_SRC_DIR}/common"
            "${NEWT_SRC_DIR}/vendor"
            "${NEWT_SRC_DIR}/ggml/include"
)

find_package(Threads REQUIRED)
target_link_libraries(newt_ffi PRIVATE common llama Threads::Threads)

if (APPLE)
    set_target_properties(newt_ffi PROPERTIES
        INSTALL_NAME_DIR "@rpath"
        BUILD_WITH_INSTALL_RPATH ON
        INSTALL_RPATH "@loader_path"
    )
elseif (UNIX)
    set_target_properties(newt_ffi PROPERTIES
        BUILD_WITH_INSTALL_RPATH ON
        INSTALL_RPATH "$ORIGIN"
    )
endif()

install(TARGETS newt_ffi
    LIBRARY DESTINATION lib
    ARCHIVE DESTINATION lib
    RUNTIME DESTINATION lib
)

# When GGML_BACKEND_DL / BUILD_SHARED_LIBS is ON, also install all shared ggml/llama runtime libs
# produced inside newt_build/bin so the consumer has a single self-contained lib/ directory.
if (BUILD_SHARED_LIBS)
    install(DIRECTORY "${CMAKE_BINARY_DIR}/bin/"
        DESTINATION lib
        OPTIONAL
        FILES_MATCHING
        PATTERN "*.so"
        PATTERN "*.so.*"
        PATTERN "*.dylib"
        PATTERN "*.dll"
    )
endif()
