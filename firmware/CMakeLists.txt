# Прошивка датчика sensorio: nRF52840, LSM6DS3, Bluetooth LE. Собирать и проверять - README.md.
cmake_minimum_required(VERSION 3.20.0)

# Ядро - ориентация и пакеты, Rust без std. Собирается раньше прошивки:
#   cd core && cargo build --release -p sensorio-device --target thumbv7em-none-eabihf
set(CORE ${CMAKE_CURRENT_LIST_DIR}/../core)
set(SENSORIO_CORE_LIB ${CORE}/target/thumbv7em-none-eabihf/release/libsensorio_device.a CACHE FILEPATH "Собранное ядро")
if(NOT EXISTS ${SENSORIO_CORE_LIB})
  message(FATAL_ERROR "Нет ядра ${SENSORIO_CORE_LIB}: собери его (команда выше) или дай -DSENSORIO_CORE_LIB=<файл>")
endif()

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(sensorio)

target_sources(app PRIVATE src/main.c src/imu.c src/link.c src/memory.c src/power.c)

add_library(sensorio_core STATIC IMPORTED GLOBAL)
set_target_properties(sensorio_core PROPERTIES
  IMPORTED_LOCATION ${SENSORIO_CORE_LIB}
  INTERFACE_INCLUDE_DIRECTORIES ${CORE}/device/include)
target_link_libraries(app PUBLIC sensorio_core)
