#!/usr/bin/env bash
# Install, launch, background, reopen; fail if the app dies. Run on an emulator.
set -ex
mkdir -p evidence
adb install app-debug.apk
adb logcat -c
adb shell am start -W -n com.terraforge.game/android.app.NativeActivity
sleep 20
adb exec-out screencap -p > evidence/launch.png
adb shell pidof com.terraforge.game
adb shell input keyevent KEYCODE_HOME
sleep 3
adb shell am start -W -n com.terraforge.game/android.app.NativeActivity
sleep 8
adb exec-out screencap -p > evidence/reopen.png
adb logcat -d > evidence/logcat.txt
adb shell pidof com.terraforge.game
! grep -E 'FATAL EXCEPTION|Fatal signal' evidence/logcat.txt
