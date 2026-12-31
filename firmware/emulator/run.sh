#!/usr/bin/env bash
# Стенд без железа: собрать датчик и «телефон», пустить их в одном эфире в эмуляторе Renode и сверить услышанное с движением.
#
#   RENODE=/путь/renode firmware/emulator/run.sh [каталог сборки]
#
# Запускать из рабочей папки Zephyr, ядро уже собрано (README.md). Код выхода: 0 - всё сошлось, 1 - есть FAIL.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
build="$(mkdir -p "${1:-build}" && cd "${1:-build}" && pwd)"
out="$build/out"

west build -b promicro_nrf52840/nrf52840/uf2 -d "$build/sensorio" "$here/.." -- \
    "-DEXTRA_CONF_FILE=$here/emulator.conf" "-DEXTRA_DTC_OVERLAY_FILE=$here/uart.overlay"
west build -b nrf52840dk/nrf52840 -d "$build/phone" "$here/phone"

rm -rf "$out"
mkdir -p "$out"
python3 "$here/make_motion.py" "$out/motion.csv" --seconds 47
"${RENODE:-renode}" --disable-xwt --console \
    -e "\$elf=@$build/sensorio/zephyr/zephyr.elf; \$phone=@$build/phone/zephyr/zephyr.elf; \$here=@$here; \$out=@$out; include @$here/run.resc" \
    >"$out/console.log" 2>&1
python3 "$here/check.py" "$out"
