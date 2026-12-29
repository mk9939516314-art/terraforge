#!/usr/bin/env bash
# Runs on an Android emulator. Results go to evidence/.
mkdir -p evidence
APP=com.terraforge.game
start() { adb shell am start -W -n $APP/android.app.NativeActivity; sleep "$1"; }
shot() { adb exec-out screencap -p > "evidence/$1.png"; }
alive() { if adb shell pidof $APP >/dev/null; then echo "PASS $1"; else echo "FAIL $1"; fi | tee -a evidence/result.txt; }

# Reproduce the reported 0.2 crash.
adb install testing/old-0.2.apk
adb logcat -c; start 15; alive old-0.2-launch
adb logcat -d | grep -E 'UnsatisfiedLinkError|cannot locate symbol|FATAL|Fatal signal' | head -20 > evidence/old-crash.txt
adb uninstall $APP

adb install testing/new.apk
adb logcat -c; start 40; alive launch; shot 1-launch
set -- $(adb shell wm size | grep -oE '[0-9]+x[0-9]+' | tail -1 | tr x ' ')
W=$1; H=$2
adb shell input swipe $((W*6/10)) $((H/2)) $((W*9/10)) $((H/2)) 800; sleep 8; alive look; shot 2-look
adb shell input swipe $((W/4)) $((H*7/10)) $((W/4)) $((H*4/10)) 4000; sleep 8; alive move; shot 3-move
adb shell input keyevent KEYCODE_HOME; sleep 4
start 20; alive reopen; shot 4-reopen
adb shell settings put system accelerometer_rotation 0
adb shell settings put system user_rotation 1; sleep 20; alive rotate; shot 5-rotate
adb logcat -d | grep -E 'FATAL|Fatal signal|cannot locate|ANR in|terraforge|vulkan' | tail -60 > evidence/logcat.txt
adb shell dumpsys meminfo $APP | head -30 > evidence/meminfo.txt
! grep -q FAIL <(grep -v old- evidence/result.txt)
