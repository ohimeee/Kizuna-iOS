# Phone benchmarks: Kizuna vs Mihon

Bash scripts that measure Kizuna and Mihon the same way on a real phone over adb. Run them from
Git Bash. They find the phone themselves (the only non-emulator device; set `BENCH_SERIAL` to pick
one, `ADB` to point at adb). Every run appends rows to `results/results.csv` (git-ignored):
`time,device,app,version,test,metric,value`.

Apps are named `kizuna` (app.kizuna) or `mihon` (app.mihon); any other package name works too.

## Tests

| Script | What it measures | Setup |
|---|---|---|
| `start.sh <app> [runs=6]` | Cold start: force-stop, then `am start -W` TotalTime | none |
| `memory.sh <app> [settle_s=10]` | Idle memory on the start screen: app PSS + WebView renderer PSS | none |
| `webtoon.sh <app> [flings=40] [label]` | Memory every 4 flings (median, peak, end) and gfxinfo frames | chapter open at page 1 |
| `frames.sh <app> [flings=8] [label]` | Frame gaps from a screen recording (fair to WebView apps) | scrollable screen open |
| `watch.sh <app> <test> [--pull \| --job <id>]` | Time until the app's ongoing notification goes | see below |
| `scoreboard.sh [filter]` | Medians per test, metric and app as a Markdown table | none |

`watch.sh` times any long job by its notification:
- Library update in Mihon: open the library, then `watch.sh mihon update --pull`.
- Library update in Kizuna: `watch.sh kizuna update --job 1001` (forces the background update job,
  which runs the same `update_library` code as the in-app one; the in-app update shows no
  notification). Open the app once after any force-stop first: force-stop drops its jobs.
- Downloads: open the title, then `watch.sh <app> download10` and pick "Download → Next 10 chapters"
  within 30 s.

## Doing it fairly

- Same title, same source, same settings in both apps. The reference title is Nano Machine on
  Aqua Manga (in both libraries). Check download settings match: Mihon 0.21.3 here has CBZ on,
  5 pages at once per source; set Kizuna's "Parallel page downloads" to the same.
- Alternate the apps and do 3+ runs of anything network-bound: one site's speed swings 2x between
  minutes (Mihon downloads: 29-70 s for the same 10 chapters).
- Webtoon: open the chapter at page 1, run `webtoon.sh <app> 16 nano341`, then
  `frames.sh <app> 8 webtoon` from where it stopped. 24 flings stay inside chapter 341's 9 pages.
- Mihon reopens a chapter at its saved page, and going back to page 1 inflates its memory (~360 instead
  of 273 MB): use "Mark as unread" on the chapter first, then open it. Its incognito mode blanks
  screenshots.
- Library updates check different titles in each app (each skips titles by its own rules, and the
  libraries differ), so compare `seconds_per_item`, not `seconds`.

## Afterwards

- Both apps go on into the next chapter at a chapter's end and mark chapters read: undo read marks
  (long-press the chapter, then "mark unread").
- Delete test downloads (select the chapters, then delete).
- In Mihon, find screens by text with `uiautomator dump`. Kizuna's WebView exposes no text, so tap
  it by coordinates from a screenshot (`adb exec-out screencap -p`). Kizuna's chapter selection
  bar only shows Delete when a selected chapter is downloaded, so the buttons shift: a blind tap
  meant for Delete once bookmarked all 342 chapters. Screenshot before tapping it. On Android,
  Delete then asks for confirmation.
- Kizuna's app log goes to logcat in every Android build: `adb logcat -s Kizuna` shows per-title
  update times (`[update]`), per-chapter download times (`[downloads]`), search and restore timings.

## Gotchas

- Git Bash rewrites `/sdcard/...` arguments; `lib.sh` sets `MSYS_NO_PATHCONV=1` and converts local
  paths with `cygpath -m`.
- gfxinfo can't see WebView raster, so Kizuna's gfxinfo frame times look better than they are; use
  `frames.sh` to compare smoothness.
- `frames.sh` counts the pause after the last fling as one long gap (~930 ms in both apps).
