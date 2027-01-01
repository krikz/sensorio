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

# потеряет процессор дорогу - журнал растёт на гигабайт в минуту: на четверти гигабайта хватит
ulimit -f 262144

# ride <каталог> <есть ли провод INT1> [ключи check.py]
ride() {
    once "$@" && return
    # Раз из шестидесяти эмулятор портит эфир: «телефон» возвращает датчику его же посылку, и так до конца проезда (#60).
    # Прошивка тут ни при чём - ещё раз. Других причин повтор не прощает.
    grep -q "phone/radio: Payload length .* longer than the max packet length" "$out/$1/renode.log" || return 1
    echo "== $1: эфир испортил эмулятор (#60), ещё раз; журнал первого - $1-echo"
    rm -rf "$out/$1-echo"
    mv "$out/$1" "$out/$1-echo"
    once "$@"
}

once() {
    local run="$out/$1"
    rm -rf "$run"
    mkdir -p "$run"
    python3 "$here/make_motion.py" "$run/motion.csv" --seconds 47
    "${RENODE:-renode}" --disable-xwt --console \
        -e "\$elf=@$build/sensorio/zephyr/zephyr.elf; \$phone=@$build/phone/zephyr/zephyr.elf; \$here=@$here; \$out=@$run; \$wired=$2; include @$here/run.resc" \
        >"$run/console.log" 2>&1
    echo "== $1"
    python3 "$here/check.py" "$run" "${@:3}"
}

failed=0
ride wired true || failed=1
ride no-wire false --no-wire || failed=1
exit $failed
