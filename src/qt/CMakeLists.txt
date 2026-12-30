# The window for Linux. `scripts/linux.sh window` builds it.
cmake_minimum_required(VERSION 3.22)
project(seekling LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
# Nothing about the computer it was built on goes into the program.
set(CMAKE_SKIP_RPATH ON)
set(CMAKE_AUTOMOC ON)
set(CMAKE_AUTORCC ON)
include(CheckPIESupported)
check_pie_supported()
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
if(NOT CMAKE_BUILD_TYPE)
    set(CMAKE_BUILD_TYPE Release)
endif()
file(READ ${CMAKE_CURRENT_SOURCE_DIR}/../../VERSION SEEKLING_VERSION)
string(STRIP "${SEEKLING_VERSION}" SEEKLING_VERSION)

# File names come from anywhere, so what the compiler and the linker have against memory errors is on. Some distributions
# set _FORTIFY_SOURCE themselves, and it needs optimization.
add_compile_options(-fstack-protector-strong -fstack-clash-protection -fcf-protection)
add_compile_options("$<$<CONFIG:Release>:-U_FORTIFY_SOURCE>" "$<$<CONFIG:Release>:-D_FORTIFY_SOURCE=2>")
# Qt asks for the OpenGL libraries, which nothing here uses.
add_link_options(-Wl,-z,relro,-z,now -Wl,--as-needed)

find_package(Qt6 6.4 REQUIRED COMPONENTS Widgets Network DBus Test)
add_library(parts STATIC server.cpp server.h model.cpp model.h files.cpp files.h news.cpp news.h window.cpp window.h)
target_link_libraries(parts PUBLIC Qt6::Widgets Qt6::Network Qt6::DBus)
target_compile_definitions(parts PUBLIC SEEKLING_VERSION="${SEEKLING_VERSION}" QT_NO_CAST_FROM_BYTEARRAY)
target_compile_options(parts PUBLIC -Wall -Wextra -Wpedantic)
add_executable(seekling main.cpp seekling.qrc)
target_link_libraries(seekling PRIVATE parts)

enable_testing()
add_executable(window_tests window_tests.cpp)
target_link_libraries(window_tests PRIVATE parts Qt6::Test)
add_test(NAME window COMMAND window_tests)
