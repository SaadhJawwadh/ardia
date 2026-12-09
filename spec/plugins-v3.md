# Plugins v3: manifest 3 runtime

Manifest 3 plugins run on `ardia-shell` (one QuickJS VM per plugin on its own thread) beside the
legacy manifest 2 plugin host. Code: `crates/ardia-app/src/plugins/v3/`.

## Where plugins live

- `<data>/Plugins/<id>/plugin.json` (installed copies, `Manager::install_from`)
- `~/.config/ardia/plugins/<id>/plugin.json` (development folders, shared with manifest 2)

Discovery only takes folders whose `plugin.json` says `"manifest": 3`, and manifest 2 discovery
(`PluginFolders::list`) skips those folders, so one folder never loads twice. An installed copy wins
over a config folder with the same id. The id must equal the folder name.

## plugin.json

```json
{
  "manifest": 3,
  "id": "opencode-sidechat",
  "name": "OpenCode Side Chat",
  "version": "1.0.0",
  "description": "…",
  "main": "src/main.ts",
  "capabilities": {
    "process": ["opencode"],
    "fs": true,
    "net": ["api.example.com"],
    "tabs": true,
    "browser": true,
    "cdp": true,
    "secrets": true,
    "clipboard": true,
    "worker": true,
    "shortcuts": true,
    "chrome": true,
    "uiOverrides": true,
    "windowRoot": true,
    "tabViewport": true,
    "webview": ["https://*.example.com"],
    "privateWindows": true
  },
  "contributes": {
    "docks": [{ "id": "x.chat", "title": "Chat", "edge": "right", "view": "src/panel.tsx" }],
    "slots": [{ "slot": "sidebar.footer", "mode": "append", "view": "src/footer.tsx" }],
    "commands": [{ "id": "x.new", "title": "New Chat" }],
    "shortcuts": [{ "command": "x.new", "keys": "mod-alt-n" }]
  }
}
```

`process`, `fs` and `net` take `true` or a list of what they use (shown on the card); the rest are
`true`/`false`. `storage` and `theme` are always available. A plugin needs `main`, a dock or a slot.

## Access Disclosure Card and grants

Settings › Plugins › Plugin Access shows one card per manifest 3 plugin, grouped by blast radius
(Subprocesses, Filesystem, Network, CDP DevTools, Engine & Browser State, Browser & Tabs, Chrome &
Window Overrides, Extensions & Page Scripts, WebView Origins, Secrets & Clipboard), with toggles:
Enabled, Private Windows, Subprocesses, Ardia Data & Config, Engine Services, UI Overrides, Replace
the Whole Window, Show Tabs in Its Panels, Show Its Web Pages, Chrome Extensions, Page Scripts and
Styles.

- Nothing runs until the user turns **Enabled** on. Approval records a hash of the plugin's id,
  name, description and declared capabilities; when a new version asks for more or renames itself,
  the plugin stays off until reviewed again, and a runtime already going stops as soon as Ardia
  rediscovers the changed, broken or deleted `plugin.json`. **Enabled** can always be turned off
  while a plugin runs, whatever its `plugin.json` now says.
- A toggle saves first, then brings the runtime in line with the latest saved grants one plugin
  change at a time, so a quick off and on never leaves an enabled plugin stopped. A grant that
  can't be saved is shown on the card and never kept; turning off still stops the plugin and says
  the change won't last past a restart.
- `capabilities.fullAccess: true` is a shorthand that requests full browser access across state,
  engine, browser, tabs, filesystem, Ardia data/config, network, subprocesses, CDP, secrets,
  clipboard, workers, shortcuts, chrome, UI overrides, windowRoot, and tabViewport. High-blast-radius
  toggles (Subprocesses, Ardia Data & Config, Engine Services, Window Root, Tab Viewport, WebView
  Origins, Private Windows) always require their own explicit grant.
- Grants live in `<data>/PluginsV3/grants.json` (the grant ledger stays write-protected from plugins
  even when Ardia Data & Config is granted).

## Host modules

| Module | What it does |
| --- | --- |
| `ardia/process` | `spawn(command, args, { cwd, env, pty, cols, rows })`, `write`, `closeStdin`, `kill`, `resize`, `list`; events `output`, `exit`. Login `PATH`. Process groups + watchdog (macOS, Linux; plus `PR_SET_PDEATHSIG` on Linux), `KILL_ON_JOB_CLOSE` job objects (Windows). PTY on macOS and Linux. |
| `ardia/fs` | `paths`, `readText`, `readBase64`, `writeText`, `writeBase64`, `stat`, `exists`, `readDir`, `mkdir`, `remove`, `rename`, `watch`/`unwatch` (event `changed`). Relative paths resolve inside the plugin's storage folder. With `capabilities.ardiaData` granted, reaches `<data>` and `<config>` while keeping `PluginsV3`, `Plugins`, `<config>/plugins`, `PluginExtensions`, `ProgramsV3`, `OfficialPlugins`, and other plugins' `PluginStorage` protected. |
| `ardia/net` | Streaming `fetch` (events `chunk`, `end`), `websocket` (events `message`, `closed`), `connect` to TCP or Unix sockets (events `data`, `closed`), `send`, `close`. |
| `ardia/storage` | Per-profile (validated against existing browser profiles) or global KV (`get`, `set`, `remove`, `keys`, `clear`, up to 64 MB per store) plus private file and append-log APIs (`readFile`, `writeFile`, `append`, `listFiles`, `removeFile`, `path`, up to 256 MB per scope, 512 MB total per plugin) under `<data>/PluginStorage/<id>/` with private permissions. When a profile is deleted, Ardia automatically wipes `<data>/PluginStorage/<id>/profiles/<profile>/` for every plugin. Local-only and excluded from Ardia Sync by default. |
| `ardia/secrets` | `get`, `set`, `remove`, `keys` in the system keychain under `v3.<id>`, a name no manifest 2 plugin can take; in memory for hidden and scratch instances. |
| `ardia/clipboard` | `readText`, `writeText`; a private clipboard for hidden and scratch instances. |
| `ardia/worker` | `start(module)`, `post`, `terminate`; event `message`. Workers run with a 512 MB heap, 10 s turn budget, and 16 MB messages, and can import `ardia/worker/self`, `ardia/storage`, `ardia/process`, `ardia/fs`, `ardia/net`, `ardia/secrets`, `ardia/clipboard`, `ardia/tabs`, `ardia/browser`, `ardia/state`, and `ardia/engine` (each gated by the plugin's declared capabilities; `ardia/cdp`, `ardia/theme`, `ardia/shortcuts`, and `ardia/chrome` run on the main plugin VM). |
| `ardia/state` | `snapshot({ include })`, `windowLayout(windowId?)`, `eventsSince(cursor?, { limit, types })`, `latestCursor()`, `apiVersion()`; events `changed`, `historyDeleted`, `profileDeleted`. Exposes full browser state (windows, tabs, groups, folders, splits, profiles, settings, bookmarks, history, downloads, closed tabs) filtered by the Private Windows grant, plus a durable host-maintained event journal (`<data>/PluginsV3/event-journal.jsonl`, non-private windows only) for catch-up across plugin restarts, crashes, hot reloads, and Safe Mode. Clearing a profile's history or deleting a profile purges prior `navigation` entries for that profile from the journal. |
| `ardia/engine` | `call(service, args, { profile })`, `profiles()`. Calls allow-listed Chromium and WebKit engine services when the Engine Services grant is on (`ac_extension*` services also require `extensions`, private profiles require `privateWindows`, and `ac_cli_*` page/DevTools services, download-folder overrides, password, autofill, cookie, local-storage, site-permission, and file services are refused — use `ardia/cdp` and `ardia/browser` for page access). |
| `ardia/tabs` | `active`, `list`, `open`, `activate`, `close`, `navigate`, `restoreLayout`; events `activeChanged`, `opened`, `updated`, `closed`, with full tab metadata (pin kind, home URL, group, split, order, favicon, audio, mute, discard, back/forward, unread count). |
| `ardia/browser` | `call(method, params)` across Ardia's control catalog, `methods()`, `windows()`. Page-reading/driving methods (`tabs.snapshot`, `tabs.pageDelta`, `tabs.networkDelta`, `tabs.act`, `tabs.waitSettled`, `tabs.hitTest`, `tabs.click`, `tabs.screenshot`, `tabs.diagnostics`, `tabs.input`, `tabs.setInterceptors`, `tabs.getInterceptors`, `tabs.answerDialog`, `offscreen`) require `cdp`, `extensions.*` requires `extensions`, `downloads.open`/`downloads.reveal` require `process`, and `files.*`, `passwords.*`, `autofill.*`, `permissions.*`, `sites.set`/`sites.reset`, `downloads.setSettings`/`downloads.keep`, `devtools.*` (use `ardia/cdp`), and `test.*` are excluded. |
| `ardia/cdp` | `attach(tabId)`, `send`, `detach`; events `event`, `detached`. |
| `ardia/theme` | `current`, `isDark`; event `changed`. |
| `ardia/shortcuts` | `register(command, keys, { when })`, `unregister`; event `fired`. Chords must start with Cmd, Ctrl, Alt or a function key. |
| `ardia/chrome` | `registerSlot`, `registerDock`, `unregister`, `commands`, `notify`; event `command`. |

## Chrome slots that render

A slot entry must name its `slot`; `mode` defaults to `append`. These slots are composed into a
window today:

- `window.root`, `content.overlay`, and `dock.left`, `dock.right`, `dock.top`, `dock.bottom`.
- `sidebar.tabRow`, once per tab row in the vertical sidebar.
- `sidebar.footer`, at the bottom of the vertical sidebar, docked or floating, with or without the
  Arc address field. While a contribution is shown, the footer grows by one 41 pt band and the tab
  list shrinks to match. `prepend` and `append` views sit above or below the profile switcher,
  `wrap` and `replace` get the stock footer as their inner element, and anything taller than the
  footer is clipped: a view cannot paint outside the footer, while the profile switcher's name
  tooltips still draw whole above it. With no contribution the footer is unchanged.
- `sidebar.root` and `tabStrip.root`, as `NativeSlot` portals inside a replaced `window.root`.

The other declared slots are accepted but not rendered yet (#8079).

## Runtime, timers, media and widgets

- Main VMs run with a 256 MB heap and 500 ms turn budget; workers run with 512 MB and 10 s.
- `setTimeout`, `clearTimeout`, `setInterval`, `clearInterval`, `requestAnimationFrame`,
  `cancelAnimationFrame`, and `performance.now()` are built into the JS runtime and wake the worker
  thread cleanly without polling when idle.
- `<img src="..." />` accepts bundled relative paths, `data:<mime>;base64,...` inline images up to
  4 MiB (`image/png`, `image/jpeg`, `image/jpg`, `image/webp`, `image/gif`, `image/svg+xml`,
  `image/bmp`, `image/x-icon`, `image/vnd.microsoft.icon`, `image/ico`), `http(s)://` URLs (gated
  by `capabilities.net` and any declared host allow-list, bounded to 16 MiB with same-host
  redirects only and a 30 s deadline), and `file://` / local paths (gated by `capabilities.fs` or
  `ardiaData` and the protected-path guard, opened once and read with a 16 MiB cap). All plugin
  images are checked to at most 8192×8192 / 16 MP decoded and share a 128 MiB per-plugin decoded
  raster budget.
- Standard native widgets in `ardia/widgets`: `TextInput`, `LiquidGlass`, `VirtualList`, `Markdown`,
  `TabViewport`, `NativeSlot`, `DockArea`, `WebView`, `Canvas`, `Favicon`, `Modal`, and `Animated`.
- `<Animated>` interpolates `x`, `y`, `width`, `height`, `opacity`, and `radius` (`linear`,
  `ease-out`, `ease-in-out`, or `spring`) directly on GPUI's render thread at native frame rate
  around its children without per-frame JS turns.

## Versioning, deletion guarantees, and sync

- **API versioning:** `plugin.json` accepts `"apiVersion": 1` (default `1`), matching
  `state.apiVersion()`. Additive methods and properties ship under `apiVersion: 1`; breaking changes
  require a major bump and clear manifest error rather than silent runtime breakage.
- **Deletion guarantees:** Plugins with state/browser/tab access carry a disclosure notice that they
  may keep their own local copy of browser data they read. Clearing history emits `historyDeleted`
  and purges prior `navigation` entries for that profile from the host event journal; deleting a
  profile emits `profileDeleted`, purges the journal, and causes the host to immediately delete
  `<data>/PluginStorage/<id>/profiles/<profile>/` across all plugins.
- **Sync policy:** Plugin storage (`<data>/PluginStorage/`) and the plugin event journal
  (`<data>/PluginsV3/event-journal.jsonl`) are local-only and excluded from Ardia Sync by default.

## Bundled extensions and page scripts

`contributes.extensions` and `capabilities.scripts` reach the plugin through a private loopback
bridge. Only the extension's background service worker, its extension pages and ISOLATED-world
content scripts get `ardiaPluginBridge` (`send`, `request`, `on`). MAIN-world scripts run in the
page's own JavaScript, so they get no bridge and no `window.postMessage` relay, on Chromium and
WebKit alike, the same way Chrome keeps `chrome.runtime` away from pages; a MAIN script that needs
the plugin hands work to an ISOLATED script of its own through the DOM.

## Lifecycle

`enable` spawns the runtime, loads `main`, then mounts docks, slots and shortcuts on the main thread.
`disable`, `reload`, `uninstall` and app exit close the plugin's teardown (processes, workers,
sockets, fetches, watches, CDP sessions, store subscriptions), release every slot, dock, keymap and
view it owns, and stop its VM. App exit gives every plugin 4 seconds in all, including one that is
still starting. Host events waiting for a plugin's VM hold at most 8 MiB; process and socket readers
wait for room instead of piling up. Work queued on a plugin's VM counts telemetry under the consent
in force when it was queued. Counts, timings and error kinds go to `ardia_telemetry::plugins_v3`
with no URLs, titles or free text.

## Plugin Inspector

Open it with ⌥⇧⌘P on macOS or Ctrl+Alt+Shift+P on Windows and Linux (the Plugin Inspector
command), from the command bar, or with **Open Plugin Inspector** in Settings › Plugins. It refreshes
every 500 ms and shows, for each manifest 3 plugin:

- **Processes**: every process tree its `ardia/process` host started, with PID, argv, CPU % and
  resident memory sampled natively (`proc_pidinfo` on macOS, `/proc/<pid>/stat` and `statm` on
  Linux, `GetProcessTimes` and `K32GetProcessMemoryInfo` on Windows; nothing is spawned), the last
  40 lines of stdout and stderr (512 bytes each), and **Kill**. Output, argv and console lines are
  shown as plain text with control, line-separator and bidi characters stripped.
- **Slots & docks**: every slot contribution and dock panel it owns. Hovering a row outlines that
  contribution in the live chrome; **Mute** hides that one contribution without stopping the plugin.
- **Extensions**, matched **userscripts and userstyles**, and the number of live bridge clients.
- **Access activity**: live per-domain call counts (`state`, `browser`, `engine`, `tabs`, `fs`,
  `net`, `process`, `cdp`) and the newest 128 observed calls with timestamps.
- **Console**: the newest 200 `console.*` lines (2 KB each) and **view render time**: last, average
  and peak milliseconds per view, measured where the shell materializes it.
- **Reload** (with the last reload's duration), **Disable**, and **Safe Mode** / **Exit Safe Mode**.

## Hot reload

Ardia watches the folder of every enabled plugin, including one whose last reload failed or whose
`plugin.json` is briefly invalid or missing, so saving the fix brings it back (FSEvents with 5 ms latency on macOS, `notify` on
Linux and Windows) and reloads once the folder has been quiet for 20 ms, or after 250 ms of
continuous saves. A rescan compares sizes, times and content hashes, reading at most 4096 directory entries (files and folders together), skipping
symbolic links, `.git`, `node_modules` and `target`. Files up to 256 KiB are content-hashed; a larger
file is compared by size and time only. Scans run on the hot reload worker, never on the caller that
enabled or stopped a plugin.

| Edited | What happens |
| --- | --- |
| `.ts`, `.tsx`, `.js`, `.jsx`, `.mjs`, `.cjs`, `.json` | That plugin restarts cleanly; other plugins keep their state. |
| `.css`, or a file a script or style declares | Userscripts and userstyles are re-read and re-applied without a restart. |
| A file inside a bundled extension | It is restaged and reloaded through the staging, journal and rollback pipeline (`ac_extensions_reload`). |
| `plugin.json` | The plugin reloads through discovery; a changed capability hash (which covers themes) needs a fresh review. |

Each reload's duration is shown in the Inspector and counted (`plugins_v3_hot_reloads`,
`plugins_v3_hot_reloads_over_budget` above 50 ms).

## Safe Mode and Crash Guard

Safe Mode restores stock chrome and pauses every manifest 3 plugin. It turns on with:

- `--safe-mode` or `ARDIA_SAFE_MODE=1`;
- Shift held while Ardia starts (macOS and Windows; hidden instances never read the keyboard);
- the Crash Guard: `<data>/PluginsV3/crash-guard.json` records each launch and is cleared once
  Ardia has run for 15 seconds or quits cleanly. Two launches with plugins on (a discovered plugin
  approved for its current capabilities and turned on) that did neither,
  within ten minutes, start the next one in Safe Mode;
- ⌘⌥⇧R on macOS or Ctrl+Alt+Shift+R on Windows and Linux, which a focused page can't swallow
  (it is in the engine's reserved set and is taken before the page on macOS), or three Escapes
  while plugin chrome is showing;
- the Plugin Inspector.

Safe Mode is a sticky latch: all 35 slots and every dock are muted, plugin shortcuts pass through,
running plugins are stopped, and enable and reload refuse, so no timer, callback or event can bring
plugin chrome or `window.root` back. Extensions the plugins installed are turned off in every loaded
profile (and in a profile that loads later) but never uninstalled, so their storage survives; Ardia
records which ones it turned off in `<data>/PluginExtensions/suspended.json` and turns only those
back on when Safe Mode ends, even after a restart. Safe Mode changes run one at a time and the latest
request wins. A single slot can be let back in from the Inspector, and
**Exit Safe Mode** unmutes everything and restarts every approved plugin.

## Docked DevTools in plugin viewports

A tab mounted only through a `TabViewport` (for example inside a replaced `window.root`) docks its
DevTools inside that viewport: the engine's DevTools layout is applied to the viewport's own size,
splitting it side by side or top to bottom, with only the outer corners rounded.

## One `window.root` view per window

A `window.root` view is mounted once for each browser window that shows it (at most 64 at a time)
and gets a `windowId` prop, so a plugin can keep a separate layout per window and only ever show
that window's own tabs.

## Reference plugins

`extras/plugins/opencode-sidechat`, `extras/plugins/kitchen-sink` and
`extras/plugins/zen-tiling-shell`, which replaces `window.root` with a tiling shell of two to four
live `TabViewport` panes and an embedded `NativeSlot`. Each window keeps its own panes; selecting a
tab shows it in the focused pane, and moving pane focus activates that pane's tab.
