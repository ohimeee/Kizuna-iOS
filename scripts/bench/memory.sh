#!/usr/bin/env bash
# Idle memory on the start screen after a cold start (app PSS + WebView renderer PSS, MB).
# Usage: memory.sh <app> [settle_s=10]
source "$(dirname "$0")/lib.sh"
APP=$1; SETTLE=${2:-10}; PKG=$(pkg_of "$APP"); ACT=$(launcher_of "$PKG"); VER=$(version_of "$PKG")
adb_ shell am force-stop "$PKG"; sleep 3
adb_ shell am start -W -n "$ACT" >/dev/null; sleep "$SETTLE"
tot=""
for i in 1 2 3; do read -r a r t < <(mem_split "$PKG"); tot="$tot $t"; echo "  sample $i: app $a + renderer $r = $t MB"; sleep 2; done
m=$(echo "$tot" | median)
record "$APP" "$VER" idle_memory total_mb "$m"
echo "$APP $VER idle memory median $m MB"
