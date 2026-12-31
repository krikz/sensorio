#!/usr/bin/env bash
# Старая прошивка в эмуляторе Espressif: грузит ли её настоящее ПЗУ ESP32-C3, открылась ли память, дошла ли она до радио.
# Дальше эмулятор не умеет: радио в нём нет, и закрытая библиотека Espressif падает.
#
#   QEMU=/путь/qemu-system-riscv32 firmware/emulator/old.sh [каталог сборки]
#
# Запускать из рабочей папки Zephyr, ядро уже собрано (README.md). Код выхода: 0 - всё сошлось, 1 - есть FAIL.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
build="$(mkdir -p "${1:-build/old}" && cd "${1:-build/old}" && pwd)"

west build -b esp32c3_supermini -d "$build" "$here/.." -- \
    "-DEXTRA_CONF_FILE=$here/emulator.conf" "-DEXTRA_DTC_OVERLAY_FILE=$here/old.overlay"

# чистый флеш, прошивка - с нуля
head -c 4M /dev/zero | tr '\0' '\377' >"$build/flash.img"
dd if="$build/zephyr/zephyr.bin" of="$build/flash.img" conv=notrunc status=none

# упала - перезапускается сама, а эмулятор на этом кончается
timeout 60 "${QEMU:-qemu-system-riscv32}" -M esp32c3 -display none -monitor none -no-reboot \
    -drive "file=$build/flash.img,if=mtd,format=raw" -serial "file:$build/old.log" >"$build/qemu.log" 2>&1

failed=0
heard() {
    if grep -qaE "$1" "$build/old.log"; then echo "PASS $2"; else
        echo "FAIL $2"
        failed=1
    fi
}
heard 'Booting Zephyr OS' "ПЗУ чипа прошивку загрузило, ядро запустилось"
heard 'fs_nvs: [0-9]+ Sectors' "память настроек открылась на чистом флеше"
heard 'BLE_INIT.*Bluetooth MAC' "дошла до радио"
heard 'Current thread: .*\(btController\)' "упала там, где эмулятору положено, - в библиотеке радио"
[ "$failed" = 0 ] || tail -n 60 "$build/old.log"
exit $failed
