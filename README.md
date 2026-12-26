<div align="center">

<img src="./src-tauri/icons/ios/AppIcon-512@2x.png" alt="Kizuna logo" width="96"/>

# Kizuna for iOS

### Your light novels and manga, on iPhone and iPad.

Free and open source. No ads, no account. The iOS member of the Kizuna family:
[Kizuna](https://github.com/ohimeee/Kizuna) for Android and [Kizuna Desktop](https://github.com/ohimeee/Kizuna-Desktop) for Windows.

[![Latest release](https://img.shields.io/github/v/release/ohimeee/Kizuna-iOS?label=release&color=ef98a6&labelColor=3b2a2e)](https://github.com/ohimeee/Kizuna-iOS/releases/latest)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache%202.0-ef98a6?labelColor=3b2a2e)](/LICENSE)
[![iOS 15+](https://img.shields.io/badge/iOS-15%2B-ef98a6?labelColor=3b2a2e)](https://github.com/ohimeee/Kizuna-iOS/releases/latest)

</div>

> **Early preview.** Kizuna for iOS is in active development. Syncing with Kizuna on Android and
> Windows isn't there yet. See [the roadmap](docs/ios-port-todo.md).

## Install with SideStore

Kizuna isn't on the App Store. You install it with [SideStore](https://sidestore.io), which signs
apps with your own free Apple account.

1. **Set up SideStore** on your iPhone by following the [official guide](https://docs.sidestore.io).
   You need a computer and a USB cable once for this. In short:
   - On the iPhone, install **LocalDevVPN** from the App Store and connect it. SideStore needs it
     to install and refresh apps (Kizuna itself works with it off).
   - On a Windows PC, install **iTunes from Apple's website** and **[iloader](https://iloader.app)**.
     Plug in the iPhone, tap **Trust**, sign in to iloader with an Apple account and choose
     **Install SideStore (Stable)**. Any Apple account works: it doesn't have to be the phone's.
   - On the iPhone: Settings → General → **VPN & Device Management**, trust your Apple account;
     on iOS 16 and later also turn on **Developer Mode** (Settings → Privacy & Security).
   - Open SideStore, sign in with the same Apple account, and refresh it once (My Apps → tap
     **7 DAYS**).
2. **Add the Kizuna source** in SideStore → Sources → **+**, and paste:
   ```
   https://github.com/ohimeee/Kizuna-iOS/releases/latest/download/source.json
   ```
3. **Install Kizuna** from that source (with LocalDevVPN connected). Updates then show up in
   SideStore → My Apps: tap **Update** (with LocalDevVPN connected). Don't delete Kizuna to
   update it: deleting the app deletes your library and downloads, updating keeps them.

Or download `Kizuna.ipa` from the [latest release](https://github.com/ohimeee/Kizuna-iOS/releases/latest)
and open it in SideStore (My Apps → **+**).

**Good to know**

- With a free Apple account, sideloaded apps expire after **7 days**. About once a week, connect
  LocalDevVPN and open SideStore so it refreshes them (or tap **7 DAYS**). If Kizuna expires, it
  won't open until you refresh it; your library and downloads are kept.
- A free account can have **3 sideloaded apps** at a time, SideStore included.
- Downloads run while Kizuna is open; iOS pauses them in the background and they resume when you
  come back.

## Features

- The same novel sources as Kizuna on Android and Windows, including sites behind a Cloudflare
  check (you complete the check yourself when a site asks)
- Manga: MangaDex, WEBTOON and about 80 more sites, with a paged or long-strip reader (18+ sources
  stay hidden until you turn on "Show 18+")
- Library with categories, updates, reading history and statistics
- A customizable novel reader: themes, fonts, text size, spacing, auto-scroll
- Offline downloads for novels and manga
- Search all sources at once, and move a title to another source with its progress
- Import your library, progress and history from a Kizuna backup on Android, and make backups of
  your own (one is also made every day)
- Swipe back, long-press to select chapters, haptics, and support for Reduce Motion

## Building

Kizuna for iOS is a [Tauri 2](https://tauri.app) app: a Rust core with a Svelte 5 UI, sharing its
code with Kizuna Desktop.

- **iOS builds** run on GitHub Actions ([`.github/workflows/ios.yml`](.github/workflows/ios.yml)):
  an unsigned IPA plus a Simulator build, smoke-tested in the iPhone Simulator
  ([Codemagic](codemagic.yaml) is a backup builder). Pushing a `v*` tag
  that matches `src-tauri/tauri.ios.conf.json` publishes a release with the IPA and the SideStore
  source.
- **On a Mac:** `npm ci`, `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`, then
  `npx tauri ios init` and `npx tauri ios dev`.
- **On Windows (UI only):** `node scripts/preview-ios.mjs --live` opens the UI in WebKit at
  iPhone size with a fake backend (needs Playwright with WebKit).

## License

Apache-2.0. See [LICENSE](LICENSE).
