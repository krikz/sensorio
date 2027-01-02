#!/usr/bin/env bash
# Приложение на настоящем Андроиде: поставить, сыграть пример, снять экраны и убедиться, что тренер сказал своё.
set -euo pipefail
name=io.github.krikz.sensorio
mkdir -p screens
shot() { adb exec-out screencap -p > "screens/$1.png"; }
# экран словами — в screens/$1.xml
words() {
  adb shell uiautomator dump /sdcard/ui.xml >/dev/null
  adb pull -q /sdcard/ui.xml "screens/$1.xml"
}
# нажать на слово $1; второе — сколько держать, мс
press() {
  words now
  local bounds left top right bottom x y
  bounds=$(grep -o "text=\"$1\"[^>]*bounds=\"[^\"]*\"" screens/now.xml | head -1 | grep -o '\[[0-9,]*\]' | tr -d '[]' | tr '\n' ',')
  IFS=, read -r left top right bottom _ <<< "$bounds"
  x=$(((left + right) / 2)) y=$(((top + bottom) / 2))
  adb shell input swipe $x $y $x $y "${2:-60}"
}
adb shell settings put global hide_error_dialogs 1 # «Pixel Launcher не отвечает» закрыл бы нас собой
adb install -r sensorio.apk
adb logcat -c
adb shell am start -W -n $name/.MainActivity
sleep 4
shot 1-start
adb shell am force-stop $name
adb shell am start -W -n $name/.MainActivity --ez example true
sleep 12
shot 2-fitting
sleep 14
shot 3-chair     # «Ниже. Сядь на стул.»
sleep 12
shot 4-praise
sleep 6
shot 5-arm
sleep 24
shot 6-summary
adb logcat -d > screens/log.txt
grep -E "FATAL EXCEPTION|UnsatisfiedLink" screens/log.txt && exit 1
words ui
grep -q "поворот" screens/ui.xml
grep -q "колени на пятках: " screens/ui.xml
grep -oE 'text="Путь [0-9]+ м, до [0-9]+ км/ч"' screens/ui.xml # спуск в объёме
adb shell input swipe 300 900 800 900 300 # повернуть его пальцем
shot 6-turned
# и сам телефон — датчик: у эмулятора гироскоп есть
adb shell pm grant $name android.permission.POST_NOTIFICATIONS
adb shell input keyevent KEYCODE_HOME
adb shell am force-stop $name
adb shell am start -W -n $name/.MainActivity
sleep 3
adb emu sensor set pressure 800 # две тысячи метров; поставить раньше, чем начнёт слушать, — иначе это прыжок
adb shell pm grant $name android.permission.ACCESS_COARSE_LOCATION
adb shell pm grant $name android.permission.ACCESS_FINE_LOCATION
adb emu geo fix 40 43 2000
press восьмёрка
sleep 1
words drill
grep -q "С груди ног не видно" screens/drill.xml # телефон-то на груди
press "в штанах"
sleep 1
shot 7-drill
words drill
if grep -q "С груди ног не видно" screens/drill.xml; then exit 1; fi
press "на груди"
press пятки
press "Показать тренеру[^\"]*" # карвинг видно со спутниками: путь включится сам
sleep 1
words show
grep -q "Путь записываю" screens/show.xml
press Поехали
sleep 5
shot 7-going
adb shell dumpsys activity services $name | grep -q "isForeground=true"
# экран погашен, телефон стоит в кармане, снег трясёт его вразнобой: человек едет прямо, потом крутит восемь поворотов по две
# секунды, каждый — на четыре метра ниже, — и останавливается
snow() { while :; do adb emu sensor set acceleration "0:$((7 + RANDOM % 6)).$((RANDOM % 10)):0"; done; }
adb shell input keyevent KEYCODE_SLEEP
snow >/dev/null &
snowing=$!
sleep 8
spot=0
for hpa in "800.4 800.8" "801.2 801.6" "802.0 802.4" "802.8 803.2"; do
  adb emu sensor set gyroscope 0:0.9:0
  adb emu sensor set pressure "${hpa% *}"
  adb emu geo fix 40 43.000$((spot += 2)) 1990 # на север, метров по десять за поворот
  sleep 2
  adb emu sensor set gyroscope 0:-0.9:0
  adb emu sensor set pressure "${hpa#* }"
  adb emu geo fix 40 43.000$((spot + 1)) 1980
  sleep 2
done
adb emu sensor set gyroscope 0:0:0
kill $snowing
wait $snowing || true
adb emu sensor set acceleration 0:9.81:0
sleep 16
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard
sleep 2
shot 8-pocket
adb logcat -d > screens/log-going.txt
if grep -E "FATAL EXCEPTION" screens/log-going.txt; then exit 1; fi
words pocket
grep -o 'text="[^"]*поворот[^"]*"' screens/pocket.xml
grep -q "Восемь поворотов, вниз на [0-9]* метр" screens/pocket.xml
grep -qE "Путь [1-9][0-9]+ м, быстрее всего" screens/pocket.xml # спутники слышны и с погашенным экраном
grep -q "Теперь десять с разгрузкой вниз" screens/pocket.xml # показал восемь вверх — просит следующий вид
# бережливый телефон глушит приложению датчики — оно замечает это само и подаёт неслышный звук
adb shell cmd sensorservice set-uid-state $name idle
sleep 3
adb shell cmd sensorservice reset-uid-state $name
adb logcat -d | grep "звук: hush.ogg"
adb logcat -d | grep -c "звук: ding.ogg" # выбрал, что оттачивать, — показали, чего ждать
press Стоп 900
sleep 2
shot 9-today
words today
grep -o 'text="Сегодня[^"]*"' screens/today.xml
grep -q "Сегодня: 1 спуск, 8 поворотов" screens/today.xml
grep -qE "1\. [0-9]+:[0-9]{2} — 8 поворотов за 1 минуту" screens/today.xml
# журнал: сегодняшний день, спуск, а нажал на него — его склон
journal() {
  press "Журнал[^\"]*"
  sleep 1
  press "1\. [0-9]*:[^\"]*"
  sleep "$2"
  shot "$1"
  words "$1"
  grep -o 'text="[^"]*спуск[^"]*"' "screens/$1.xml"
  grep -q 'text="Сегодня, ' "screens/$1.xml"
  grep -q 'text="1 спуск, 8 поворотов' "screens/$1.xml"
  grep -q 'text="1-й спуск: 8 поворотов, [0-9]* м вниз' "screens/$1.xml"
  press Закрыть
}
journal 9-journal 1
# телефон погас на морозе посреди записи: журнал о ней не знает, а вместо хвоста у неё нули. Приложение слушает её само и находит тот же спуск
adb root
sleep 3
adb wait-for-device
adb shell am force-stop $name
home=/data/data/$name
adb shell "cd $home && rm files/journal.txt && sed -i '/name=\"heard\"/,/<\/set>/d' shared_prefs/trainer.xml"
adb shell "cd $home/files/records && for one in *; do truncate -s -1500 \$one; head -c 36000 /dev/zero >> \$one; done; ls -l"
adb shell am start -W -n $name/.MainActivity
sleep 8
journal 9-journal-again 4
# приседания: телефон в кармане штанов, бедро за секунду ложится и за секунду встаёт — четыре раза
press Присед
press Поехали
sleep 7
for _ in 1 2 3 4; do
  adb emu sensor set gyroscope 1.57:0:0
  adb emu sensor set acceleration 0:6.9:-6.9
  sleep 1
  adb emu sensor set gyroscope 0:0:0
  adb emu sensor set acceleration 0:0:-9.81
  sleep 0.5
  adb emu sensor set gyroscope -1.57:0:0
  adb emu sensor set acceleration 0:6.9:-6.9
  sleep 1
  adb emu sensor set gyroscope 0:0:0
  adb emu sensor set acceleration 0:9.81:0
  sleep 1
done
shot 9-squats
press Стоп 900
sleep 2
shot 10-set
words squats
grep -o 'text="[^"]*приседани[^"]*"' screens/squats.xml
grep -q "Четыре приседания" screens/squats.xml
adb logcat -d > screens/log-squats.txt
if grep -E "FATAL EXCEPTION" screens/log-squats.txt; then exit 1; fi
# обновление: прикинуться первой версией, увидеть настоящий последний выпуск, скачать его — и дойти до вопроса Андроида
adb shell appops set $name REQUEST_INSTALL_PACKAGES allow
adb shell am force-stop $name
adb shell am start -W -n $name/.MainActivity --ei pretend 1
sleep 8
shot 11-renewal
press "Обновить до [0-9.]*"
for _ in $(seq 30); do
  sleep 2
  words install
  grep -q "packageinstaller" screens/install.xml && grep -qi "update" screens/install.xml && break
done
shot 12-install
grep -o 'text="[^"]*"' screens/install.xml | sort -u
grep -qi 'text="[^"]*update this app' screens/install.xml
echo "примерка, пример, итог, карман, приседания и обновление — живы"
