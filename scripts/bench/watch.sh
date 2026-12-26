#!/usr/bin/env bash
# Times a long job by the app's ongoing notification: waits for one to appear, then for all of
# the app's ongoing notifications to go. For updates it also records how many titles were checked
# (the largest progress max the notification showed), since the two apps' libraries differ; for
# downloads that number is pages per chapter, so it isn't recorded.
# Start the job yourself right before or after starting this, or let this start it:
#   --pull      a library pull-to-refresh (have the library screen open)
#   --job <id>  force a JobScheduler job (Kizuna's background update is 1001; the app must have
#               been opened since its last force-stop, which drops its jobs)
# Usage: watch.sh <app> <test name: update|download|restore|...> [--pull | --job <id>] [timeout_s=1800]
source "$(dirname "$0")/lib.sh"
APP=$1; TEST=$2; shift 2; PULL=""; JOB=""
case "${1:-}" in
  --pull) PULL=1; shift ;;
  --job) JOB=$2; shift 2 ;;
esac
TIMEOUT=${1:-1800}
PKG=$(pkg_of "$APP"); VER=$(version_of "$PKG")
# "<ongoing count> <largest progressMax among them>"
ongoing() {
  sh_ dumpsys notification --noredact | awk -v p="pkg=$PKG " '
    /NotificationRecord\(/ { on = (index($0, p) && $0 ~ /flags=[A-Z_|]*ONGOING_EVENT/); if (on) n++ }
    on && /android.progressMax=Integer/ { gsub(/[^0-9]/, "", $0); if ($0+0 > m) m = $0+0 }
    END { print n+0, m+0 }'
}
[ -n "$PULL" ] && pull_down
[ -n "$JOB" ] && adb_ shell cmd jobscheduler run -f "$PKG" "$JOB" >/dev/null
t0=$(date +%s.%N); seen=""; items=0
while :; do
  read -r n m < <(ongoing); now=$(date +%s.%N)
  [ "${m:-0}" -gt "$items" ] && items=$m
  if [ "${n:-0}" -gt 0 ]; then seen=1
  elif [ -n "$seen" ]; then break
  elif awk "BEGIN{exit !($now-$t0 > 30)}"; then echo "no ongoing notification from $PKG within 30 s" >&2; exit 1
  fi
  awk "BEGIN{exit !($now-$t0 > $TIMEOUT)}" && { echo "timed out" >&2; exit 1; }
  sleep 0.5
done
s=$(awk "BEGIN{printf \"%.1f\", $(date +%s.%N)-$t0}")
record "$APP" "$VER" "$TEST" seconds "$s"
if [ "$items" -gt 0 ] && [ "${TEST#download}" = "$TEST" ]; then
  per=$(awk "BEGIN{printf \"%.2f\", $s/$items}")
  record "$APP" "$VER" "$TEST" items "$items"
  record "$APP" "$VER" "$TEST" seconds_per_item "$per"
  echo "$APP $VER $TEST: $s s for $items items ($per s each)"
else
  echo "$APP $VER $TEST: $s s"
fi
