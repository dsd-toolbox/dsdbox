# For the fuzz jobs (CMAKE_TOOLCHAIN_FILE): lets gcc build libFLAC and libogg with AddressSanitizer when it has no
# libasan of its own. CMake's feature checks then only compile and never link, and the sanitizer runtime comes from
# the Rust toolchain when the fuzz target is linked. Checks for a function always answer yes this way; the two that
# matter here (fseeko, lround) are in glibc.
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
