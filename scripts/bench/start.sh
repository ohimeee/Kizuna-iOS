#!/usr/bin/env bash
# Cold start: force-stop, then `am start -W` TotalTime (until the first real frame; Kizuna's
# splash holds that frame until the library is drawn). Usage: start.sh <app> [runs=6]
source "$(dirname "$0")/lib.sh"
APP=$1; RUNS=${2:-6}; PKG=$(pkg_of "$APP"); ACT=$(launcher_of "$PKG"); VER=$(version_of "$PKG")
times=""
for i in $(seq 1 "$RUNS"); do
  adb_ shell am force-stop "$PKG"; sleep 3
  t=$(sh_ am start -W -n "$ACT" | awk '/TotalTime/{print $2}')
  [ -n "$t" ] && { times="$times $t"; record "$APP" "$VER" start total_ms "$t"; }
  sleep 4
done
adb_ shell input keyevent KEYCODE_HOME
echo "$APP $VER cold start ms:$times  median $(echo "$times" | median)"
