#!/usr/bin/env bash
# Приложение на настоящем Андроиде: поставить, сыграть пример, снять экраны и убедиться, что тренер сказал своё.
set -euo pipefail
name=io.github.krikz.sensorio
mkdir -p screens
shot() { adb exec-out screencap -p > "screens/$1.png"; }
adb install -r sensorio.apk
adb logcat -c
adb shell am start -W -n $name/.MainActivity
sleep 4
shot 1-start
adb shell am force-stop $name
adb shell am start -W -n $name/.MainActivity --ez example true
sleep 9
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
adb shell uiautomator dump /sdcard/ui.xml >/dev/null
adb pull -q /sdcard/ui.xml screens/ui.xml
grep -q "поворот" screens/ui.xml
grep -q "колени на пятках: " screens/ui.xml
# и сам телефон — датчик: у эмулятора гироскоп есть
adb shell pm grant $name android.permission.POST_NOTIFICATIONS
adb shell input keyevent KEYCODE_HOME
adb shell am force-stop $name
adb shell am start -W -n $name/.MainActivity
sleep 3
adb shell uiautomator dump /sdcard/ui.xml >/dev/null
adb pull -q /sdcard/ui.xml screens/ready.xml
bounds=$(grep -o 'text="Поехали"[^>]*bounds="[^"]*"' screens/ready.xml | grep -o '\[[0-9,]*\]' | tr -d '[]' | tr '\n' ',')
IFS=, read -r left top right bottom _ <<< "$bounds"
adb shell input tap $(((left + right) / 2)) $(((top + bottom) / 2))
sleep 5
shot 7-going
adb shell dumpsys activity services $name | grep -q "isForeground=true"
# экран погашен, телефон стоит в кармане, человек крутит восемь поворотов по две секунды — и останавливается
adb emu sensor set acceleration 0:9.81:0
adb shell input keyevent KEYCODE_SLEEP
for _ in 1 2 3 4; do
  adb emu sensor set gyroscope 0:0.9:0
  sleep 2
  adb emu sensor set gyroscope 0:-0.9:0
  sleep 2
done
adb emu sensor set gyroscope 0:0:0
sleep 16
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard
sleep 2
shot 8-pocket
adb logcat -d > screens/log-going.txt
if grep -E "FATAL EXCEPTION" screens/log-going.txt; then exit 1; fi
adb shell uiautomator dump /sdcard/ui.xml >/dev/null
adb pull -q /sdcard/ui.xml screens/pocket.xml
grep -o 'text="[^"]*поворот[^"]*"' screens/pocket.xml
grep -q "Восемь поворотов" screens/pocket.xml
echo "примерка, пример, итог и карман — живы"
