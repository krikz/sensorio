# «Телефон» для стенда: подключается к датчику и печатает всё, что тот прислал.
cmake_minimum_required(VERSION 3.20.0)
find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(phone)

target_sources(app PRIVATE src/main.c)
