---
date: 2026-12-14
headline: Mac Sync, passkeys, and whole-page zoom reach Android.
---

Ardia for Android now ships with Mac Sync enabled in release builds, full Android Passkeys settings, whole-page zoom, and expanded system integration, alongside security, media, content-blocking, and gesture fixes.

## New

- **Mac Sync in release builds.** Connect Ardia for Android to your Mac with a sync folder and 24-word recovery phrase (via QR code or manual entry) to sync open tabs, Spaces, bookmarks, history, Send to Your Mac, and the Your Mac's Tabs home-screen widget and shortcut. End-to-end encryption keeps your keys on your devices.
- **Passkeys and Credential Manager settings.** Settings › Passwords & Passkeys is always available on Android with a live **Use Passkeys in Ardia** toggle, readiness status with WebView provider details, and a shortcut to Android's Credential Provider settings. Websites use your chosen password manager through Android's Credential Manager once that provider allowlists Ardia.
- **Whole-page zoom.** Page Zoom in Site Settings scales the entire page layout and media proportionally from 50% to 300%, instead of scaling text alone.
- **Hide Distracting Items.** Choose **Hide Distracting Items** in the page menu to tap and hide elements on any site, undo changes before saving, and restore them anytime from **Show Hidden Items**. Hidden rules save per site in normal tabs and stay ephemeral in Incognito.
- **Open in App.** When a native Android app handles the current web page, the page menu offers **Open in App** to hand the link directly to that app rather than another browser.
- **Share Sheet links and Space pickers.** Sharing text with multiple links lets you open or send all extracted links or pick one, choose a Phone Space for **Open in Ardia** or **Save for Later**, and pick a Mac Space when sending tabs to your synced devices.
- **System Search tab indexing.** Non-incognito open and pinned tabs are indexed as Android dynamic shortcuts so you can jump straight back into a tab from system search. Private and Incognito tabs are never indexed, and closed tabs are pruned automatically.
- **User CA certificates and local HTML files.** Ardia now honors user-installed CA certificates alongside system authorities, and safely opens local `.html`, `.htm`, and `.xhtml` files (`content://` and `file://`) in a sandboxed local tab.

## Fixed

- **Content-blocker and scriptlet hardening.** Bounded filter parsing, BOM normalization, stricter regex/backtracking and scriptlet validation, atomic compiled-list writes, symlink checks, and thread-safe consent-gated blocker counters prevent malformed lists or concurrent refreshes from corrupting blocking state.
- **Talk to Me voice download integrity.** Voice pack installs verify SHA-256 checksums on both download and staged reads, fsync files and parent directories before atomic commit, reject symlinks in store and staging paths, enforce HTTP scheme and size bounds, and recover cleanly from interrupted downloads.
- **System media controls, paused seeks, and tab discard restore.** System media controls and notifications now reliably resume playback after a pause, keep paused seek positions synchronized across the Mini Player and Android MediaSession, clear properly on Stop or dismiss, and preserve and restore playback position across tab discard and revive.
- **Search Tray, Tab Deck, gestures, and clean link copying.** Fixed Search Tray keyboard and dismiss races, edge-swipe back and forward gesture settling alongside pull-to-refresh and scrolling areas, Tab Deck touch ownership and close confirmations, and whitespace trimming when copying links without tracking parameters.

## Verification

- **Kotlin unit suites (`gradle-locked`, Robolectric + JVM):** Verified `SyncOfferTest` (4/4), `:app:testDebugUnitTest` (39/39 across `ShareSheetTest`, `SystemSnapshotTest`, `TabSearchIndexTest`, `LocalHtmlAccessTest`, `NetworkSecurityConfigTest`, `TileServicesTest`, and `WidgetColorsTest`), plus Wave 1 and Wave 2 suites (`com.ardia.blocking.*` + `PageScriptletsTest` + `PendingCounts*` + `PhoneBlockingTest`: 134/134; `com.ardia.talk.*`: 109/109; `com.ardia.browser.PageMedia*`: 122/122; `PagePasskeysUnitTest` + `LoginsModuleTest`: 14/14; `PageCapabilitiesTest` + `PageZoomTest` + `PageDistractionsTest` + `ExternalAppOpenerTest` + `PageScriptsTest` + `PageMotionTest`: 50/50; gesture/drag suites: 35/35).
- **Phone TypeScript typecheck & unit tests:** `pnpm --dir apps/phone run typecheck` and `pnpm --dir apps/phone test` (1,430/1,430 passed, covering Passkeys readiness, `nav`, `pageMenu`, `hideItems`, `nowPlaying`, `linkCopy`, `linkRules`, and `one-sqlite-engine`).
- **Release packaging & conventions checks:** `apps/phone/scripts/check-release-apk` verifies `bool/ardia_sync_offered` is `true`, `apps/phone/test/release/sign-release-apk.test.sh` passed, `python3 apps/phone/test/r8/check-names.py --self-test` passed, and `node apps/browser/src/conventions.test.mjs` passed (32/32).
