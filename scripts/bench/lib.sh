# Shared helpers for the phone benchmarks (sourced by the other scripts, not run directly).
#
# Env:
#   BENCH_SERIAL  adb serial of the phone (default: the only non-emulator device)
#   ADB           path to adb (default: $ANDROID_HOME/platform-tools/adb, then C:/Android/Sdk)
# Results are appended to scripts/bench/results/results.csv (git-ignored).

set -u
BENCH_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RESULTS="$BENCH_DIR/results/results.csv"
mkdir -p "$BENCH_DIR/results"
[ -f "$RESULTS" ] || echo "time,device,app,version,test,metric,value" > "$RESULTS"

if [ -z "${ADB:-}" ]; then
  for c in "${ANDROID_HOME:-}/platform-tools/adb" "${ANDROID_HOME:-}/platform-tools/adb.exe" /c/Android/Sdk/platform-tools/adb.exe; do
    [ -x "$c" ] && ADB="$c" && break
  done
fi
[ -n "${ADB:-}" ] || { echo "adb not found: set ADB" >&2; exit 1; }
# Git Bash would rewrite /sdcard/... arguments into Windows paths.
export MSYS_NO_PATHCONV=1

if [ -z "${BENCH_SERIAL:-}" ]; then
  BENCH_SERIAL=$("$ADB" devices | tr -d '\r' | awk 'NR>1 && $2=="device" && $1 !~ /^emulator-/ {print $1}' | head -1)
fi
[ -n "$BENCH_SERIAL" ] || { echo "no phone found: connect it or set BENCH_SERIAL" >&2; exit 1; }

# Local paths for Windows programs (adb.exe, ffprobe) under Git Bash, where path rewriting is off.
winpath() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }

adb_() { "$ADB" -s "$BENCH_SERIAL" "$@"; }
sh_() { adb_ shell "$@" | tr -d '\r'; }

# App short names -> package. Add more here to compare other apps.
pkg_of() {
  case "$1" in
    kizuna) echo app.kizuna ;;
    mihon) echo app.mihon ;;
    *) echo "$1" ;;
  esac
}
launcher_of() { sh_ cmd package resolve-activity --brief "$1" | tail -1; }
version_of() { sh_ dumpsys package "$1" | awk -F= '/versionName=/{print $2; exit}'; }
device_name() { sh_ getprop ro.product.model; }

# Total PSS of a package or pid, in MB.
pss() { sh_ dumpsys meminfo "$1" | awk '/TOTAL PSS:/{print int($3/1024); exit}'; }

# The WebView renderer of a package: Chromium's sandboxed process whose ProcessRecord ends in
# /u0a<appid>i<n> (the app's uid). Empty for apps without a WebView renderer.
renderer_pid() {
  local appid
  appid=$(sh_ dumpsys package "$1" | awk -F'[= ]+' '/(appId|userId)=/{for(i=1;i<=NF;i++) if($i=="appId"||$i=="userId") {print $(i+1); exit}}')
  [ -n "$appid" ] || return 0
  appid=$((appid % 100000 - 10000))
  sh_ dumpsys activity processes | grep -E "ProcessRecord\{[0-9a-f]+ [0-9]+:com\.(google\.)?android\.webview:sandboxed_process[^ ]*/u0a${appid}i[0-9]+\}" \
    | head -1 | sed -E 's/.*ProcessRecord\{[0-9a-f]+ ([0-9]+):.*/\1/'
}

# app pss + renderer pss ("app renderer total"), MB.
mem_split() {
  local p r rp=0
  p=$(pss "$1"); r=$(renderer_pid "$1")
  [ -n "$r" ] && rp=$(pss "$r")
  echo "${p:-0} ${rp:-0} $(( ${p:-0} + ${rp:-0} ))"
}

foreground_pkg() { sh_ dumpsys window | awk -F'[ /}]' '/mCurrentFocus=/{for(i=1;i<=NF;i++) if($i ~ /^[a-z][a-z0-9_]*(\.[a-z0-9_]+)+$/) {print $i; exit}}'; }

record() { # app version test metric value
  echo "$(date +%Y-%m-%dT%H:%M:%S),$(device_name | tr ',' ' '),$1,$2,$3,$4,$5" >> "$RESULTS"
}

median() { tr ' ' '\n' | grep -v '^$' | sort -n | awk '{a[NR]=$1} END{if(NR==0){print ""; exit} if(NR%2) print a[(NR+1)/2]; else print int((a[NR/2]+a[NR/2+1])/2)}'; }

# Screen size in input coordinates (the override size if one is set).
read -r SCREEN_W SCREEN_H < <(sh_ wm size | awk -F'[ x]' '/size:/{w=$(NF-1); h=$NF} END{print w, h}')
# A reading fling: from 80% to 25% of the height in 180 ms.
fling_down() { adb_ shell input swipe $((SCREEN_W/2)) $((SCREEN_H*80/100)) $((SCREEN_W/2)) $((SCREEN_H*25/100)) 180; }
# Pull to refresh: a slow drag down from just under the top bar.
pull_down() { adb_ shell input swipe $((SCREEN_W/2)) $((SCREEN_H*22/100)) $((SCREEN_W/2)) $((SCREEN_H*70/100)) 600; }
