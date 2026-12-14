# Phone: iPhone and Android

Rules for `apps/phone` and `packages/phone`. The root `AGENTS.md` still applies; the phone's architecture and
tooling are in `docs/phone.md`.

## Platform capabilities

Before adding an entitlement or a release signing requirement, read the vendor's documented platform availability.
A macOS or Mac Catalyst entitlement is not evidence of an iOS requirement. Verify the supported browser API path,
the effective signed binary and provisioning profile separately from simulator behavior. A successful simulator
ceremony does not prove entitlement enforcement or that a newly added key caused the success.

## Both phones get the same features
- **Every feature and fix reaches iPhone and Android.** Code in `apps/phone/src` is shared, so it is on both by
  default. When a change needs native code, write the Swift (`packages/phone/ios`, `apps/phone/ios`) and the Kotlin
  (`packages/phone/android`, `apps/phone/android`) in the same PR.
- **The implementation may differ, the feature may not.** Each phone uses its own native pieces where it has them.
  What the user can do, and what it remembers, is the same on both.
- **Check it on both phones** (a simulator or a real phone each) before calling it done.
- **When one phone can't follow in the same PR,** say so in the PR description, open an issue for the other phone,
  and add a row to "Known gaps" below. Delete the row in the PR that closes the gap.
- **Read "Known gaps" before starting phone work.** When your change touches an area with a gap, close the gap as
  part of it when that is reasonable.

## Known gaps
Updated on `feat/android-release` (2026-12-14). Check a row on a phone before building from it.

On iPhone, missing on Android:

| Feature | Android today |
|---|---|
| Clearing cookies and cache for a time range | all time only; history follows the range |
| Incognito on every phone | needs a System WebView with profiles, else it asks for a WebView update |
| Archived tabs in system search | open and pinned non-incognito tabs are indexed via dynamic shortcuts (`TabSearchIndex`); archived tabs stay unindexed |

On Android, missing on iPhone:

| Feature | iPhone today |
|---|---|
| Hide Distracting Items (#8667) | absent (`PageViewModule.swift` does not implement `startHideItems` / `clearHiddenItems` / `hiddenItemsCount`) |
| Manual Open in App page menu row (#8373) | automatic Universal Links preference only (`openUniversalLink`); no `canOpenInApp` / `openInApp` page menu action |

Waiting on the owner (the other phone may have no way to match):
- Handoff of the current page between iPhone and Mac.
- Search and Voice Search widgets on the Lock Screen.
- Checking for and installing updates inside the app (Android); iPhone updates through TestFlight and the App Store.
- Assistant phrases for search, voice search, Incognito and opening a link (#5713). Google's assistant reads an app's
  actions only from a Google Play listing, and Ardia for Android ships as an APK. Automation apps can already start
  all four through the `ardia://` links and `WEB_SEARCH`.
- Passkey privileged-app allowlisting on Android (#5699, #6046): Ardia configures WebView browser mode
  (`WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER`), declares `CREDENTIAL_MANAGER_SET_ORIGIN`, and provides Settings ›
  Passwords & Passkeys (live toggle, readiness diagnostics, and Android Credential Provider settings launcher); third-party
  password managers (Google Password Manager, 1Password, Bitwarden) must still add Ardia's package names and signing
  SHA-256 fingerprints (`docs/phone.md` › Passkeys on Android) to their privileged-app allowlists before accepting
  website origins from Ardia.

## Intended differences
These are decided and are not gaps:
- iPhone uses the system context menus and action sheets; Android draws its own menus.
- Pinch to Summarize and Browse for Me use Apple Intelligence on iPhone, and Gemini Nano or the user's connected
  ChatGPT plan on Android.
- Material You is Android's own.
- Liquid Glass is drawn differently on each phone; the look is the same.
- Control Center controls on iPhone are Quick Settings tiles on Android.
- Full Page screenshots on iPhone is Capture more on Android.
- Synced passwords fill only in Ardia's own tabs, including private tabs, on both iPhone and Android
  (owner, 2026-12-03).
