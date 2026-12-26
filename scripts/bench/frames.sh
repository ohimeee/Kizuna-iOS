#!/usr/bin/env bash
# Smoothness as the screen shows it, fair to WebView apps (gfxinfo can't see WebView raster).
# screenrecord writes a frame only when the screen changes, so the gaps between frame times
# while scrolling show stutters. Run with a scrollable screen open (a webtoon chapter, the
# library). Needs ffprobe on PATH. Usage: frames.sh <app> [flings=8] [label=scroll]
source "$(dirname "$0")/lib.sh"
APP=$1; N=${2:-8}; LABEL=${3:-scroll}; PKG=$(pkg_of "$APP"); VER=$(version_of "$PKG")
fg=$(foreground_pkg)
[ "$fg" = "$PKG" ] || { echo "open the screen to scroll in $PKG first (in front: $fg)" >&2; exit 1; }
secs=$(( N * 7 / 10 + 2 ))
adb_ shell rm -f /sdcard/bench-frames.mp4
adb_ shell screenrecord --time-limit "$secs" --size 540x1200 --bit-rate 8000000 /sdcard/bench-frames.mp4 &
rec=$!; sleep 1
for i in $(seq 1 "$N"); do fling_down; sleep 0.6; done
wait $rec; sleep 1
out="$BENCH_DIR/results/frames-$APP-$(date +%H%M%S).mp4"
adb_ pull /sdcard/bench-frames.mp4 "$(winpath "$out")" >/dev/null
adb_ shell rm -f /sdcard/bench-frames.mp4
ffprobe -v error -select_streams v:0 -show_entries frame=pts_time -of csv=p=0 "$(winpath "$out")" | awk -v app="$APP" '
  { t[NR]=$1 }
  END {
    # Skip the first and last 0.5 s (recording start/stop), then look at gaps between frames.
    n=0; big=0; huge=0; max=0
    for (i=2; i<=NR; i++) {
      if (t[i] < t[1]+0.5 || t[i] > t[NR]-0.5) continue
      g=(t[i]-t[i-1])*1000; n++
      if (g>max) max=g
      if (g>25) big++
      if (g>50) huge++
    }
    span=t[NR]-t[1]
    printf "%d %.1f %d %d %.0f\n", NR, (span>0? NR/span : 0), big, huge, max
  }' > "$BENCH_DIR/results/.frames"
read -r total fps big huge max < "$BENCH_DIR/results/.frames"
for kv in "fps $fps" "gaps_over_25ms $big" "gaps_over_50ms $huge" "max_gap_ms $max"; do
  set -- $kv; record "$APP" "$VER" "frames:$LABEL" "$1" "$2"
done
echo "$APP $VER frames ($LABEL): $total frames, ${fps} fps on average"
echo "  gaps over 25 ms: $big, over 50 ms: $huge, longest ${max} ms   (video: $out)"
echo "  note: pauses between flings also show as gaps once a fling stops; compare apps with the same N"
