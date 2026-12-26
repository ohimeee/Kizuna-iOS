# Kizuna iOS port: todo

Tauri 2 iOS target of Kizuna Desktop. Built on GitHub Actions (no Mac), installed with SideStore.
Tick items as they land. Each phase ends with something testable in the CI Simulator screenshots.

## Phase 0: Build pipeline
- [x] Worktree `D:\Coding\Kizuna-iOS` (branch `ios`) and public repo `ohimeee/Kizuna-iOS`
- [x] Desktop-only plugins (updater, process, window-state) gated with `cfg(desktop)`
- [x] Capabilities split into shared `default.json` and `desktop.json`
- [x] `tauri.ios.conf.json` (identifier `app.kizuna.ios`, iOS 15+)
- [x] CI: `tauri ios init`, unsigned IPA via `tauri ios build --no-sign`
- [x] CI: Simulator build, launch, screenshots and app log as artifacts
- [x] CI: a `v*` tag matching `tauri.ios.conf.json` publishes a release with `Kizuna.ipa` + `source.json` (not used yet: releases need the owner's OK)

## Phase 1: Launch and core
- [x] App starts in the Simulator (first run shows onboarding: Rust core, DB and settings work on iOS)
- [x] Onboarding on phones: no download-folder step or manga choice, compact stepper, stacked choices
- [x] Manga engine off on iOS (no Java spawn; manga tab hidden or "coming soon")
- [x] Data dirs inside the app sandbox (database, sources, downloads under Application Support; image cache in Caches on phones, not backed up). downloads folder excluded from iCloud backup (plugin `excludeFromBackup`, set at startup off the main thread)
- [x] Novel sources on iOS: CI self-test installed NovelFire, browsed, opened Shadow Slave (3256 chapters), read a chapter (11k chars) in 52 s
- [x] On-screen error/log view (no Safari inspector without a Mac)

- [x] CI self-test: `KIZUNA_SMOKE=1` runs index → install → popular → details → chapters → text in the Simulator (`src-tauri/src/smoke.rs`)

## Phase 2: Mobile layout
- [x] iPhone preview on Windows: `node scripts/preview-ios.mjs [--live] [page]` (fake backend, Playwright WebKit)
- [x] Novel details stacks cleanly on phones; long-press selects chapters (taps then toggle)
- [x] Bottom tab bar on narrow screens instead of the NavRail
- [x] Safe areas (`viewport-fit=cover`, `env(safe-area-inset-*)`) for notch and home bar
- [x] Touch targets 44 px minimum; hover-only affordances get a tap equivalent
- [x] Hide keyboard-shortcut tables and keycaps on touch devices
- [x] Library and browse grids: 3 columns on phones (2 on SE); source rows like Android (row = Popular, "Latest" button)
- [x] Settings (More) adapted: hide download location, updater, desktop-only options
- [x] Phone More = Android's More: logo, Downloaded only + Incognito toggles, Download queue / Categories / Data and storage, Settings / Support Us / About / Help (each opens `/more?section=...`)
- [x] Statistics: Desktop's stats merged from `main`; phone More gets a Statistics row ("342 chapters read · 21m today") opening `/more/stats`, whose chart and calendar now fit phone widths (calendar squares shrink; "Today" becomes the date); iPad/desktop keep the summary card. Feedback goes through the relay into Kizuna-Desktop issues
- [~] Reader: status bar hides with the reader's bars (plugin `statusBar`, overrides the root controller's prefersStatusBarHidden); needs a CI build + look
- [x] Reader bars blur on older WebKit (`-webkit-backdrop-filter`) and clear the home indicator
- [x] 16 px inputs on touch (iOS zooms on focus below that); no tap flash, no text inflation
- [x] Dialogs as bottom sheets on phones
- [x] iPad layout: rail + two-pane novel page in portrait and landscape (checked in the iPad Pro 11 preview)

## Phase 3: Gestures and feel
- [x] Swipe-back from the left edge to go back (page follows the finger; off on tab roots)
- [x] Reader taps toggle the bars (parity: Android has no tap zones, see novel-reader-ui-notes.md)
- [x] Chapter ends: "Next" pill (existing) + touch pull-down-past-the-top for the previous chapter (Android parity)
- [x] Momentum scrolling everywhere, no rubber-band glitches in nested scrollers (WKWebView gives inner scrollers momentum; `overscroll-behavior: none` on the document so the app never bounces as a whole, `contain` on `.scroll` lists; iOS 16+)
- [x] Haptics on key actions (long-press select, add to library, swipe back) via tauri-plugin-haptics
- [x] Page transitions (phones, View Transitions = iOS 18+): forward slides in from the right, back slides out, tab switches crossfade; tab bar stays still; skipped after an edge swipe, for reader chapter switches and with Reduce Motion. Needs a real-device look
- [x] Respect Reduce Motion (global rule in app.css)

## Phase 4: Platform features
- [x] Backup import through the iOS Files picker (no `accept` filter on iOS: .tachibk has no UTType)
- [x] Downloads queue runs while the app is open, pauses in the background, resumes on return (only an automatic pause is undone; the chapter cut off by the suspension is re-queued within 20 s of returning; manga pages retry twice)
- [x] Share sheet for novel links (details top bar on iOS; native UIActivityViewController with an iPad popover anchor). WebView/open-in-browser now resolve manga plugins' site paths against baseUrl (`webUrl`). Needs a CI build + look
- [x] App icon set (opaque, `src-tauri/icons/ios/`)
- [x] Launch screen in splash pink (`scripts/patch-ios-project.py`, run after `tauri ios init`)
- [x] Dark/light follows the system theme option (web side already did; native UI now follows the app's Light/Dark choice via the plugin's `appearance`: status bar text, verification sheet, pickers). Needs a CI build + look

## Phase 5: Cloudflare sites
- [x] Fixed: page `fetch` ran on about:blank (statement-list script was a syntax error in the iOS eval wrapper); CI now shows the real Cloudflare check in the sheet
- [x] Swift Tauri plugin `plugins/kizuna-browser`: WKWebView page doing page `fetch`; `browser.rs` talks to a `PageOps` (desktop window / iOS plugin). CI: Webnovel's real check appears in the sheet; solving it needs a person on a device
- [x] Show the WKWebView as a "Verify you're human" sheet when a check needs the user (Close / swipe down ends the wait; never auto-solve or hide it)
- [x] The plugin page requests desktop sites (`preferredContentMode = .desktop`, Safari's own "Request Desktop Website"): Webnovel sent the phone page to m.webnovel.com, so the page's fetch to www was cross-origin ("Load failed"). Needs an Appetize check
- [x] 2026-12-05: per-host mobile mode made Webnovel's m. catalog come back as mobile markup (0 chapters; the plugin parses the desktop catalog). Now desktop pages everywhere (like Desktop's WebView2) and browser.rs follows cross-origin redirects: if the page lands on another origin (m. -> www), the request goes to the same path there, remembered per origin (`MOVED`)
- [x] Covers in a JS manga source's grid went straight from the WebView (no Referer / imageHeaders: pstatic "Referral Denied", MangaDex 403): `/browse/[sourceId]` now uses `coverSrc` like the library. Source icons: favicon.ico often fails in iOS WebKit, so SourceIcon retries with the PNG favicon service
- [~] Cookies: the page uses the default WKWebsiteDataStore (shared with the main UI); `cookie()` reads it for Rust

## Phase 6: Manga (JS manga plugins, decided over WASM: reuses the proven QuickJS engine)
- [x] Plugin `kind: "manga"` + `pageList(chapterUrl)` (engine `Call::Pages`, `plugins::pages`)
- [x] Routing: browse saves the kind; refresh, library update and `manga_pages` use the JS plugin when the source is one; `kimg` images fetched with the plugin's Referer
- [x] `manga-sources/` index (kept out of the Android novel index) merged into the source list
- [x] MangaDex plugin (official API, honest `Kizuna/...` User-Agent): popular/latest/search/details/chapters/pages checked live in Node
- [x] iOS self-test runs the manga chain: MangaDex, The Eminence in Shadow, 100 chapters, 37 pages, 377 KB page image
- [x] Plugin `imageHeaders` (MangaDex's cover host rejects browser UAs)
- [x] Manga reader on touch: paged = swipe to turn (page follows the finger), pinch-zoom + pan, double-tap 2.5x, tap zones after a 260 ms double-tap wait; webtoon = native scroll, pinch/double-tap zoom the strip (live transform, real layout on release). Status bar hides with the bars, home-indicator padding. `scripts/test-manga-gestures.mjs` (14 checks, WebKit). Needs a real-device feel check
- [x] Manga downloads for JS sources: pages fetched directly with the plugin's Referer, `imageHeaders` and each page's own headers (shared `plugin_image` with the kimg route); the CI self-test downloads a MangaDex chapter through the queue code
- [x] WEBTOON (official, free; HTML lists + the mobile episodes JSON API; Referer from baseUrl). Checked live in Node and its selectors through the app's Rust `html.rs`
- [x] Themes: `manga-sources/<theme>/theme.js` + `sites.json` -> `node scripts/gen-themes.mjs` writes one plugin per site and the index entries. Madara: 42 sites (Keiyoushi's 138 safe/mixed Madara sites probed; 42 pass popular->details->chapters->pages->image in Node). MangaBox: Mangabat (tested), Mangakakalot + NatoManga (behind Cloudflare: in-app verification, untested here)
- [x] MangaKatana (hand-written) and the MangaThemesia theme: 27 of Keiyoushi's 71 safe/mixed sites pass the whole chain (label lookups go one selector at a time: html.rs `:contains()` doesn't work inside comma lists)
- [x] "Show 18+" checkbox in phone Browse → Manga → Extensions (Desktop's `mangaShowNsfw` setting): 18+ sources are hidden until ticked (installed ones stay listed) and carry an 18+ tag. `nsfw: true` in sites.json → index entries; 37 sites flagged from Keiyoushi's `contentWarning` (MIXED or NSFW; NatoManga like Mangakakalot)
- [x] Themes 1.2: one cover per card when a card also has a badge image (TonizuToon), ShortPixel CDN wrappers unwrapped (Niji Translations)
- [~] More sources: 13 more sites added 2026-12-26, 6 dead or rebuilt ones removed (82 in all; `scripts/manga-filters.mjs source` tests them from list to page image). 37 sites ask for a check and need an in-app test by a person; 30 MangaThemesia sites were never tested, 28 need theme work. Mangago skipped on purpose (encrypted + scrambled images to block apps)

## Phase 7: Distribution
- [x] SideStore source JSON generated by CI on each release (`scripts/sidestore-source.mjs`)
- [x] README install guide (SideStore setup, adding the source)
- [x] What's new, GitHub link and report form use the Kizuna-iOS repo and iOS version on mobile
- [x] Appetize (2026-11-29, solved 2026-11-30: use a RELEASE Simulator build = manual workflow run; it shows onboarding on iPhone 14 Pro / iOS 17.2): debug Simulator build uploads fine (arm64 accepted) but sits on the pink launch screen for 40+ s on iPhone 14 Pro / iOS 17.2, while CI (newer iOS) reaches the library in <10 s. Also hangs on iOS 18.2, and Appetize's Debug Logs stay EMPTY (freeze before any logging). CI never tests a fresh install launched WITHOUT KIZUNA_SMOKE (what Appetize does). Next: add a CI step that installs fresh and launches without the self-test, screenshot after 20 s, and reproduce/fix there (no Appetize minutes)
  - 2026-11-30, CI run 46279951619: the fresh-install launch ran last on a warm Simulator and mounted in ~2 s (no repro). The FIRST launch after boot (with the self-test) took 40 s: Rust setup done in 1 s, index.html served at +16 s, but the main frame only committed at +40 s, right after the hidden browser window's page load finished; layer-tree commits were ~14 s late. CI now cold-launches WITHOUT the self-test first (`fresh-launch.png`, `cold-log.txt`). If that hangs: look at main-thread work at launch (hidden browser window, sync plugin calls). If not: one Appetize run of the breadcrumb build shows the last step reached
  - 2026-11-30, later: plain cold launches in CI vary (6 s, then 26 s: WebKit's helper processes took 4+ s to start and its page process sat 13 s before committing index.html), but always load. On Appetize (iOS 17.2) the latest builds show a BLACK screen (app launched, our window never shown; it starts hidden and the 4 s fallback `show()` didn't help) for 2+ min, and Debug Logs stay empty even with NSLog (their docs say NSLog/Logger is captured; the build was confirmed replaced). Free-plan sessions also end after ~2 min of no touches (Inactivity Timeout): tap the screen to keep one alive
  - Now: debug builds draw each startup step on screen (kizuna-browser `StartupOverlay`, its own window above everything, hides 5 s after `ui: settings loaded`); CI screenshots it at 8 s (`cold-8s.png`). Next Appetize run: the last line shown is where it hangs; no lines at all = main thread blocked
  - Result: still black, no overlay text. Cause found: Appetize never paints DEBUG builds (another Tauri iOS app hit the same: process alive, then no logs, no network, no paint; their release build renders on iOS 17.2 and 26.0: github.com/macro-inc/macro/pull/6359). CI's Simulator can't catch it. Manual workflow runs now build release (`profile` input, default release; `ipa` checkbox for the device IPA): upload that Kizuna-sim.zip to Appetize
  - Confirmed 2026-11-30: the release build (run 46339478699, 12.6 MB binary vs 143 MB debug) shows onboarding on Appetize iOS 17.2. Follow-up: there the onboarding card stops short with a pink band below it (CI's iOS 26 screenshot fills the screen): check the layout's height units on iOS 17
- [x] App icon: the generated Xcode project kept Tauri's logo; `scripts/patch-ios-project.py` now copies `src-tauri/icons/ios` into it (2026-11-30)
  - 2026-12-04 Appetize pass (iOS 17.2, release): no pink band anymore. Found and fixed: the novel reader's vertical seek bar moved left-right (a range input with `writing-mode: vertical-lr` needs Safari 17.4+; now its own pointer-driven slider, `role=slider`, keys work); the Novels/Manga switch took a full-width row (now a compact pill in the Sources/Extensions row on phones); MangaDex's top titles showed no chapters (they're licensed: every English chapter is an externalUrl, e.g. Webnovel; plugin 1.1.0 lists them as "(on webnovel.com)" with the external URL, the reader explains and offers Open in browser); most manga covers blank: Madara/MangaThemesia dropped ALL covers of a page when one card had only a data: placeholder (position matching; themes 1.1 keep one entry per card); image route now caps downloads at 6 at a time, retries once, caches plugin headers instead of running the plugin per image; a failed kimg cover retries once in the UI, then logs its reason to the on-screen error log (first 3). Re-check covers on Appetize
- [x] Backup builder: `codemagic.yaml` (workflow `ios-simulator`, Mac mini M2, started by hand on codemagic.io) builds the same Appetize zip when GitHub has no Apple-silicon runners (2026-12-04: jobs queued 15 min, then cancelled "not acquired by Runner"). No self-test there, to save free minutes. Works: first run 2026-12-05 built the zip in 6m41s (cold, on b259f41); 500 free macOS minutes a month. Free builds can wait in a queue at US daytime too
- [x] v0.1.0 prepared (2026-12-05): release notes (`docs/releases/0.1.0.md`), SideStore listing mentions manga, README install steps (iloader, LocalDevVPN, Developer Mode), source.json generated from a real IPA and checked (bundle id app.kizuna.ios 0.1.0 matches the IPA, icon URL live). To publish, after the iPhone test and with the owner's OK: `git tag v0.1.0 && git push ios-origin v0.1.0` (the tag build uses full LTO, needs the self-test to pass, then attaches Kizuna.ipa + source.json)
- [x] MangaDex 1.2.0: external-only chapters hidden again, like Mihon's MangaDex (Keiyoushi drops externalUrl chapters without pages); a title with only those says it's a licensed release (shown in place of "No chapters"). The novel page's open-in-browser rows were removed
- [ ] Friend's-iPhone test pass (performance, gestures, Cloudflare)

## 0.2.0: Android's and Desktop's work on iPhone
- [x] Merged Desktop 0.5.0 / Android 1.4.0; iOS keeps its manga sources, build files, Select button and opening at the last read chapter
- [x] Backups, library list and logs through the iOS save and share sheets, pages to Photos, sites in an in-app page, reload when iOS stops the web page (Swift: compiles only on a Mac builder)
- [x] Everything listed in `docs/releases/0.2.0.md`, checked in the WebKit preview: `scripts/test-ios-ui.mjs` (116 checks), `scripts/test-manga-gestures.mjs` (33)
- [x] Appetize (iOS 17.2, 2026-12-26): reading, dark panels, filters, downloads and their order, backup and restore, in-app pages, Aqua Manga, turning the phone. After a turn iOS kept giving the page (and the window) the old way's margins: `app.css` now places them by how the phone is held
- [ ] On an iPhone: update over 0.1.1, save / share / Photos by long press, adding a font, downloads around a real suspension
- [ ] Off on iOS for now: sync, app lock, Clear cookies, Wi-Fi only, rotation lock

## Later
- [ ] Phone sync with Android/Desktop (see Kizuna-Desktop `docs/phone-backup-and-sync-plan.md`)
- [-] Trackers (AniList, MAL): skipped 2026-12-05, the users don't use AniList/MAL; phone sync matters more. If it ever comes back: the Android app uses Mihon's client IDs, so Kizuna needs its own registrations
