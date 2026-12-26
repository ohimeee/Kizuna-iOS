#!/usr/bin/env bash
# Webtoon reading: run with a chapter already open at its first page in the app's long-strip
# reader (Kizuna's WebView exposes no text to uiautomator, so opening it is a manual step).
# Flings down N times, samples memory every 4 flings, then reads gfxinfo frame stats.
# Stop before the chapter's end in Mihon: it carries on into the next chapter and marks it read.
# Usage: webtoon.sh <app> [flings=40] [label=chapter]
source "$(dirname "$0")/lib.sh"
APP=$1; N=${2:-40}; LABEL=${3:-chapter}; PKG=$(pkg_of "$APP"); VER=$(version_of "$PKG")
fg=$(foreground_pkg)
[ "$fg" = "$PKG" ] || { echo "open a chapter in $PKG first (in front: $fg)" >&2; exit 1; }
adb_ shell dumpsys gfxinfo "$PKG" reset >/dev/null
peak=0; samples=""
for i in $(seq 1 "$N"); do
  fling_down; sleep 0.7
  if [ $((i % 4)) -eq 0 ]; then
    read -r a r t < <(mem_split "$PKG"); samples="$samples $t"; [ "$t" -gt "$peak" ] && peak=$t
  fi
done
sleep 2
read -r a r end < <(mem_split "$PKG")
mid=$(echo "$samples" | median)
g=$(sh_ dumpsys gfxinfo "$PKG")
frames=$(echo "$g" | awk -F': ' '/^Total frames rendered/{print $2; exit}')
janky=$(echo "$g" | awk -F'[: (]+' '/^Janky frames:/{print $3; exit}')
p50=$(echo "$g" | awk '/^50th percentile/{print $3+0; exit}')
p99=$(echo "$g" | awk '/^99th percentile/{print $3+0; exit}')
for kv in "median_mb $mid" "peak_mb $peak" "end_mb $end" "frames $frames" "janky $janky" "p50_ms $p50" "p99_ms $p99"; do
  set -- $kv; record "$APP" "$VER" "webtoon:$LABEL" "$1" "$2"
done
echo "$APP $VER webtoon ($LABEL, $N flings): memory samples MB:$samples"
echo "  median $mid  peak $peak  end $end (app $a + renderer $r)"
echo "  frames $frames  janky $janky  p50 ${p50}ms  p99 ${p99}ms"
if [ "$r" -gt 0 ]; then echo "  note: WebView raster runs in the renderer, so gfxinfo undercounts its frame times (use frames.sh)"; fi
