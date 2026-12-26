# Third-party code

The `eu.kanade.tachiyomi` packages here (source API, network helpers, interceptors) are copied from
[Kizuna](https://github.com/ohimeee/Kizuna) (`source-api` and `core/common`), itself a fork of
[Mihon](https://github.com/mihonapp/mihon). Licensed under the Apache License 2.0; copyright the
Mihon and Tachiyomi open source projects and contributors.

They are what Mihon extensions link against when loaded in-process. Changes from the originals:
Mihon's DI annotations removed, `NetworkHelper` rewritten (WebView cookies, no preferences),
`CloudflareInterceptor` is a pass-through stand-in (Kizuna never bypasses bot checks), `AppInfo`
trimmed.
