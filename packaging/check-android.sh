#!/usr/bin/env bash
set -euo pipefail
app=org.gamewaffle.player
apk=${1:-GameWaffle-Player.apk}
fixture=web-built/demo.waffle
future=${2:-web-built/future-abi.waffle}
if [[ ! -s "$future" ]]; then
  echo 'Missing the future-ABI fixture. Generate it with node packaging/future-abi-fixture.mjs web-built/demo.waffle web-built/future-abi.waffle.' >&2
  exit 1
fi
if [[ $(adb shell getprop ro.kernel.qemu | tr -d '\r') != 1 ]]; then
  echo 'Run this check on the Android emulator.' >&2
  exit 1
fi
if unzip -Z1 "$apk" | awk '/\.waffle$/ { found=1 } END { exit !found }'; then
  echo 'The player APK contains a cartridge.' >&2
  exit 1
fi
adb install -r "$apk"
adb shell pm clear "$app"
adb logcat -c
adb shell mkdir -p /sdcard/Download/GameWaffleTest/Fixtures
adb push "$fixture" /sdcard/Download/GameWaffleTest/Fixtures/Smoke.waffle
adb push "$future" /sdcard/Download/GameWaffleTest/Fixtures/Future.waffle
adb push web-built/v3-playground.waffle /sdcard/Download/GameWaffleTest/Fixtures/V3.waffle
adb push examples/climb-ducky-climb/download/Climb-Ducky-Climb.waffle /sdcard/Download/GameWaffleTest/Fixtures/Ducky.waffle
adb shell am start -W -n "$app/.LibraryActivity"
python3 - <<'PYLIBRARY'
import re
import subprocess
import time
import xml.etree.ElementTree as ET

def adb(*args):
    return subprocess.check_output(['adb', *args], timeout=20)

def wait(label, click=False, attempts=8):
    for _ in range(attempts):
        try:
            adb('shell', 'uiautomator', 'dump', '/sdcard/gamewaffle-test.xml')
            xml = ET.fromstring(adb('exec-out', 'cat', '/sdcard/gamewaffle-test.xml'))
            for node in xml.iter('node'):
                if label.casefold() in [node.get(key, '').casefold() for key in ('text', 'content-desc')]:
                    if node.get('enabled') != 'true':
                        continue
                    x0, y0, x1, y1 = map(int, re.findall(r'\d+', node.get('bounds')))
                    if click:
                        adb('shell', 'input', 'tap', str((x0 + x1) // 2), str((y0 + y1) // 2))
                    return x0, y0, x1, y1
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired, ET.ParseError):
            pass
        time.sleep(.5)
    raise AssertionError('Missing Android UI label: ' + label)

wait('Choose the folder that contains your cartridges.')
wait('Choose folder', click=True)
for _ in range(6):
    try:
        wait('Download', click=True, attempts=1)
        break
    except AssertionError:
        adb('shell', 'input', 'keyevent', 'KEYCODE_BACK')
wait('GameWaffleTest', click=True)
wait('Use this folder', click=True)
wait('Allow', click=True)
wait('Future ABI Test', click=True)
wait('Update GameWaffle Player to open this cartridge.')
wait('OK', click=True)
pid = adb('shell', 'pidof', 'org.gamewaffle.player').strip()
wait('V3 WASM Playground', click=True)
wait('Game display')
wait('Game menu', click=True)
wait('Game library', click=True)
wait('Basalt Works', click=True)
display = wait('Game display')
gamepad = wait('Touch gamepad')
assert display[3] <= gamepad[1], 'The portrait gamepad overlaps gameplay'
assert adb('shell', 'pidof', 'org.gamewaffle.player').strip() == pid, 'The player quit after rejecting a future ABI'
for _ in range(2):
    wait('Game menu', click=True)
    wait('Game library', click=True)
    wait('Climb, Ducky, Climb!', click=True)
    wait('Game display')
    assert adb('shell', 'pidof', 'org.gamewaffle.player').strip() == pid, 'Reopening SDL quit the Android app'
    adb('shell', 'input', 'keyevent', 'KEYCODE_ENTER')
PYLIBRARY
adb shell pidof "$app" >/dev/null
adb shell input keyevent KEYCODE_F5
sleep 1
adb shell input keyevent KEYCODE_F2
adb shell input keyevent KEYCODE_F9
sleep 1
adb shell pidof "$app" >/dev/null
adb logcat -b crash -d > android-crashes.txt
if grep -F "$app" android-crashes.txt; then exit 1; fi

ndk=${ANDROID_NDK_LATEST_HOME:-${ANDROID_NDK_HOME:?Set the Android NDK directory}}
"$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/x86_64-linux-android24-clang" \
    packaging/check-android-core.c -ldl -o android-core-check
unzip -p GameWaffle-Libretro-android-x86_64.zip gamewaffle_libretro.so > gamewaffle_libretro.so
adb push android-core-check gamewaffle_libretro.so /data/local/tmp/
adb push "$fixture" /data/local/tmp/android-demo.waffle
adb shell 'cd /data/local/tmp && chmod 755 android-core-check && timeout 60s ./android-core-check ./gamewaffle_libretro.so android-demo.waffle'

# Exercise the same V3 state/continuation fixture directly on Android.
adb push check-v3-x86_64 /data/local/tmp/check-v3
adb push web-built/v3-test.waffle /data/local/tmp/v3-test.waffle
adb shell 'cd /data/local/tmp && chmod 755 check-v3 && timeout 60s ./check-v3 v3-test.waffle'
