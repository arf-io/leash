cmake_minimum_required(VERSION 3.20)
project(LeashMockPlayer LANGUAGES C)

# leash-play: plays the mock screens in design/mock/scenes live, in one process, at the
# terminal's frame rate. Built on the installed Nocturne SDK 2 and its app kit (apps/kit of
# the SDK source tree, which is not part of the installed files):
#
#   cmake -S design/mock/player -B build-mock \
#         -DCMAKE_PREFIX_PATH=/path/to/nocturne-sdk/install \
#         -DNOCTURNE_KIT_DIR=/path/to/nocturne-sdk/apps/kit
#   cmake --build build-mock
#   build-mock/leash-play design/mock/scenes
find_package(Nocturne 2.0 CONFIG REQUIRED COMPONENTS graph spatial simulation)
set(NOCTURNE_KIT_DIR "" CACHE PATH "apps/kit of the Nocturne SDK source tree")
if(NOT EXISTS "${NOCTURNE_KIT_DIR}/nk_app.c")
  message(FATAL_ERROR "Set NOCTURNE_KIT_DIR to apps/kit of the Nocturne SDK source tree")
endif()
if(NOT CMAKE_BUILD_TYPE)
  set(CMAKE_BUILD_TYPE Release)
endif()
set(CMAKE_C_STANDARD 99)
set(CMAKE_C_STANDARD_REQUIRED ON)

add_library(mock_kit STATIC ${NOCTURNE_KIT_DIR}/nk_color.c ${NOCTURNE_KIT_DIR}/nk_ink.c ${NOCTURNE_KIT_DIR}/nk_app.c
            ${NOCTURNE_KIT_DIR}/nk_sky.c ${NOCTURNE_KIT_DIR}/nk_shell.c)
target_link_libraries(mock_kit PUBLIC Nocturne::posix_host Nocturne::graph Nocturne::spatial Nocturne::simulation m)
target_include_directories(mock_kit PUBLIC ${NOCTURNE_KIT_DIR})
target_compile_definitions(mock_kit PUBLIC _XOPEN_SOURCE=700 _DARWIN_C_SOURCE)
if(TARGET Nocturne::web_host)
  target_link_libraries(mock_kit PUBLIC Nocturne::web_host)
  target_compile_definitions(mock_kit PUBLIC NK_WEB_HOST)
endif()
include(CheckSymbolExists)
set(CMAKE_REQUIRED_LIBRARIES Nocturne::posix_host)
check_symbol_exists(nt_posix_host_tune "nocturne/posix_host.h" NK_HAVE_POSIX_TUNE)
unset(CMAKE_REQUIRED_LIBRARIES)
if(NK_HAVE_POSIX_TUNE)
  target_compile_definitions(mock_kit PUBLIC NK_POSIX_TUNE)
endif()

add_executable(leash-play leash_play.c)
target_link_libraries(leash-play PRIVATE mock_kit)
target_compile_options(leash-play PRIVATE -Wall -Wextra)
