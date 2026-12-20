cmake_minimum_required(VERSION 3.20)

project(Arenix LANGUAGES C CXX)

find_program(CARGO_EXECUTABLE cargo REQUIRED)

set(RUST_TARGET_DIR "${CMAKE_CURRENT_BINARY_DIR}/cargo-target")
set(RUST_LIBRARY "${RUST_TARGET_DIR}/release/libregion_alloc.a")

add_custom_target(
    arenix_rust_build ALL
    COMMAND ${CARGO_EXECUTABLE} build
            --release
            --locked
            --target-dir "${RUST_TARGET_DIR}"
    WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
    BYPRODUCTS "${RUST_LIBRARY}"
    VERBATIM
)

add_library(region_alloc STATIC IMPORTED GLOBAL)

set_target_properties(
    region_alloc PROPERTIES
    IMPORTED_LOCATION "${RUST_LIBRARY}"
)

add_dependencies(region_alloc arenix_rust_build)

if(DEFINED RA_INCLUDE_DIR)
    target_include_directories(
        region_alloc INTERFACE "${RA_INCLUDE_DIR}"
    )
endif()