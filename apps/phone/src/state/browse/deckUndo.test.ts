import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { createStore } from "zustand/vanilla";
import * as tabsState from "../tabs/tabsState.ts";
import * as spaces from "../tabs/spaces.ts";
import * as words from "../../lib/sharedWords.ts";
import { drawnPages } from "./drawnPages.ts";
import type { ToastCard } from "../toasts/store.ts";

function load<T>(relative: string, modules: Record<string, unknown>): T {
  const path = fileURLToPath(new URL(relative, import.meta.url));
  const source = ts.transpileModule(readFileSync(path, "utf8"), {
    fileName: path,
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText;
  const module = { exports: {} };
  const require = createRequire(path);
  new Function("exports", "require", "module", "__filename", "__dirname", source)(
    module.exports,
    (name: string) => name in modules ? modules[name] : name === "zustand" ? require(name) : {},
    module, path, dirname(path),
  );
  return module.exports as T;
}

function harness(os: "ios" | "android") {
  const noop = () => undefined;
  let toast: ToastCard | null = null;
  const counts: string[] = [];
  const search = { open: false, incognitoOnCancel: null as boolean | null };
  const database = {};
  const rows = new Map<string, tabsState.TabsData["open"][number]>();
  const telemetry = load<typeof import("../telemetry/telemetry.ts")>("../telemetry/telemetry.ts", {
    "../../lib/telemetryGate": { createGate: () => ({ count: (field: string) => counts.push(field) }) },
    "../app/launchFlags": { isDemoSession: () => false },
  });
  const tabs = load<typeof import("../tabs/store.ts")>("../tabs/store.ts", {
    "./tabsState": tabsState,
    "../../lib/sharedWords": words,
    "../telemetry/telemetry": telemetry,
    "../toasts/store": { showToast: (card: ToastCard) => { toast = card; } },
    "../store/database": { tabDatabase: () => database },
    "../store/browserDatabase": {
      commitTabChanges: (_db: unknown, change: { put: tabsState.TabsData["open"]; remove: string[] }) => {
        for (const tab of change.put) rows.set(tab.id, tab);
        for (const id of change.remove) rows.delete(id);
        return [];
      },
      readArchivedTab: (_db: unknown, id: string) => rows.get(id) ?? null,
    },
    "./pictures": { forTheDatabase: (tab: unknown) => tab, forgetPictures: noop },
    "./warmPictures": { forgetWarmPictures: noop },
    "./privatePages": { privatePagesRefused: () => false },
    "../pages/store": { endPages: noop, deletePageSnapshots: noop, snapshotsCommitted: noop, savePageState: async () => null },
    "../../platform/lab": { labTrace: noop },
  });
  let data: tabsState.TabsData = { ...tabsState.emptyTabs(), spaces: { current: "home", defaultId: "home", known: ["home", "work"] } };
  for (const [index, id] of ["d", "a", "c", "b"].entries()) {
    data = tabsState.openTab(data, { url: `https://${id}.example/`, origin: "typed", isPrivate: false, profileSyncId: "home" }, index + 1, id).change.data;
  }
  tabs.useTabs.setState(data);
  const browse = load<typeof import("./store.ts")>("./store.ts", {
    "react-native": { Platform: { OS: os } },
    "../tabs/store": tabs,
    "../tabs/tabsState": tabsState,
    "../tabs/spaces": spaces,
    "../../lib/sharedWords": words,
    "../telemetry/telemetry": telemetry,
    "../toasts/store": { showToast: (card: ToastCard) => { toast = card; } },
    "../search/store": {
      searchState: () => search,
      dismissSearch: () => { search.open = false; search.incognitoOnCancel = null; },
      presentSearch: (_origin: string, _query: string, was: boolean) => { search.open = true; search.incognitoOnCancel = was; },
    },
    "../sync/store": {
      pickSpace: (space: string) => tabs.applyTabSpaces({ ...tabs.currentTabs().spaces, current: space }),
      syncData: () => ({ pickedProfileId: null }),
    },
    "../library/store": { useLibrary: createStore(() => ({ open: false })) },
    "../onboarding/store": { useOnboarding: createStore(() => ({ showing: false })) },
    "../settings/nav": { settingsNav: () => ({ open: false }) },
    "../page/store": { pageUi: () => ({ menuOpen: false, readerTabId: null, press: null }) },
    "./deckPull": { deckPull: { stage: { value: 0 } }, PULL_STAGE: { idle: 0 }, deckPullGrowing: () => null, deckPullArmed: () => null, showPulledPage: noop },
    "./deckTurn": { deckRevisionOf: () => "", noteDeckRevision: noop },
    "./drawnPages": { drawnPages },
    "../app/screenLayout": { useScreenLayout: createStore(() => ({ layout: { name: "phone" } })) },
    "../pages/store": { settled: async (run: () => unknown) => run() },
    "../../platform/links": { setHidesFromRecents: noop },
    "../../platform/lab": { labTrace: noop },
    "../app/interactionPerf": { markTiming: noop },
    "./archiveCard": { hideArchiveCard: noop },
  });
  browse.useBrowse.setState({ surface: "deck" });
  const undo = () => {
    assert.ok(toast?.action);
    return toast.action.run;
  };
  const visible = () => tabsState.deckOrder(tabs.currentTabs()).filter((tab) => tab.isPrivate === tabs.useTabs.getState().incognito).map((tab) => tab.id);
  return { tabs, browse, counts, search, undo, visible, rows };
}

test("Close All Undo returns the manually restored front tab and persists every member's final rank", () => {
  const h = harness("ios");
  h.browse.closeAllFromDeck();
  assert.equal(h.tabs.restoreArchivedTab(h.rows.get("b")!), true);
  const front = h.tabs.reopenClosedTab();
  assert.equal(front?.id, "b");
  assert.deepEqual(h.visible(), ["d", "a", "c", "b"]);
  assert.equal(h.tabs.currentTabs().selectedId, "b");
  const persisted = [...h.rows.values()];
  assert.deepEqual(h.tabs.currentTabs().open, h.tabs.currentTabs().open.map((tab) => h.rows.get(tab.id)));
  const relaunched = tabsState.launchTabs(persisted, 0);
  assert.deepEqual(tabsState.deckOrder(relaunched).map((tab) => tab.id), ["d", "a", "c", "b"]);
  assert.equal(relaunched.selectedId, "b");
});

for (const os of ["ios", "android"] as const) {
  for (const privateSearch of [false, true]) {
    test(`${os}: Close All Undo returns an already restored survivor and leaves ${privateSearch ? "Incognito" : "regular"} search`, (t) => {
      const h = harness(os);
      h.browse.closeAllFromDeck();
      const undo = h.undo();
      assert.equal(h.tabs.deleteArchivedTabsById(["b", "c"]), 2);
      for (const id of ["a", "d"]) assert.equal(h.tabs.restoreArchivedTab(h.rows.get(id)!), true);
      assert.deepEqual(h.visible(), ["a", "d"]);
      if (privateSearch) h.browse.newIncognitoTab();
      else h.browse.newTab();
      h.browse.useBrowse.setState({ sheet: "archive" });
      assert.equal(h.search.open, true);
      const reopen = t.mock.method(h.tabs, "reopenClosedTab");
      undo();
      assert.equal(reopen.mock.calls[0]?.result?.id, "a");
      assert.equal(h.tabs.useTabs.getState().incognito, false);
      assert.equal(h.search.open, false);
      assert.equal(h.search.incognitoOnCancel, null);
      assert.equal(h.browse.useBrowse.getState().sheet, null);
      assert.equal(h.browse.useBrowse.getState().surface, "deck");
      assert.deepEqual(h.visible(), ["d", "a"]);
      assert.equal(h.tabs.currentTabs().selectedId, "a");
      assert.deepEqual(h.tabs.currentTabs().undo, []);
      assert.deepEqual(h.counts, privateSearch ? [] : ["close_all_undone"]);
      undo();
      assert.equal(h.tabs.reopenClosedTab(), null);
      assert.deepEqual(h.counts, privateSearch ? [] : ["close_all_undone"]);
    });

    test(`${os}: Close All Undo leaves ${privateSearch ? "Incognito" : "regular"} search, restores space, order and front card`, () => {
      const h = harness(os);
      h.browse.closeAllFromDeck();
      const undo = h.undo();
      assert.equal(h.browse.useBrowse.getState().surface, "start");
      h.tabs.applyTabSpaces({ ...h.tabs.currentTabs().spaces, current: "work" });
      if (privateSearch) h.browse.newIncognitoTab();
      else h.browse.newTab();
      h.browse.useBrowse.setState({ sheet: "archive" });
      assert.equal(h.search.open, true);
      undo();
      assert.equal(h.tabs.useTabs.getState().incognito, false);
      assert.equal(h.search.open, false);
      assert.equal(h.search.incognitoOnCancel, null);
      assert.equal(h.browse.useBrowse.getState().sheet, null);
      assert.equal(h.browse.useBrowse.getState().surface, "deck");
      assert.equal(h.tabs.currentTabs().spaces.current, "home");
      assert.deepEqual(h.visible(), ["d", "a", "c", "b"]);
      assert.equal(h.tabs.currentTabs().selectedId, "b");
      assert.equal(h.counts.filter((field) => field === "close_all_undone").length, privateSearch ? 0 : 1);
      undo();
      assert.equal(h.counts.filter((field) => field === "close_all_undone").length, privateSearch ? 0 : 1);
    });
  }
}

for (const selected of [false, true]) {
  for (const from of [null, "home"]) {
    test(`Move to Space Undo restores a ${selected ? "selected" : "background"} tab from ${from}`, () => {
      const h = harness("ios");
      const id = selected ? "b" : "a";
      h.tabs.useTabs.setState((state) => ({ open: state.open.map((tab) => tab.id === id ? { ...tab, profileSyncId: from } : tab) }));
      h.tabs.moveTabToSpace(id, "work", "Work");
      const undo = h.undo();
      assert.equal(tabsState.findTab(h.tabs.currentTabs(), id)?.profileSyncId, "work");
      undo();
      assert.equal(tabsState.findTab(h.tabs.currentTabs(), id)?.profileSyncId, from);
      assert.equal(h.tabs.currentTabs().selectedId, "b");
      assert.ok(h.visible().includes(id));
      assert.deepEqual(h.counts, ["tabs_moved_to_space", "move_to_space_undone"]);
      undo();
      assert.deepEqual(h.counts, ["tabs_moved_to_space", "move_to_space_undone"]);
    });
  }
}

test("Move Undo preserves Incognito search and its private front tab", () => {
  const h = harness("android");
  h.tabs.moveTabToSpace("b", "work", "Work");
  const undo = h.undo();
  h.browse.newIncognitoTab();
  const privateTab = tabsState.openTab(h.tabs.currentTabs(), { url: "https://private.example/", origin: "typed", isPrivate: true }, 10, "private");
  h.tabs.useTabs.setState(privateTab.change.data);
  undo();
  assert.equal(tabsState.findTab(h.tabs.currentTabs(), "b")?.profileSyncId, "home");
  assert.equal(h.tabs.useTabs.getState().incognito, true);
  assert.equal(h.tabs.currentTabs().selectedId, "private");
  assert.equal(h.search.open, true);
  assert.deepEqual(h.visible(), ["private"]);
  assert.deepEqual(h.counts, ["tabs_moved_to_space"]);
});

test("Move Undo preserves a newly selected space and does nothing after its tab closes", () => {
  const h = harness("android");
  h.tabs.moveTabToSpace("b", "work", "Work");
  const undo = h.undo();
  h.tabs.applyTabSpaces({ ...h.tabs.currentTabs().spaces, current: "work" });
  undo();
  assert.equal(h.tabs.currentTabs().spaces.current, "work");
  assert.equal(h.tabs.currentTabs().selectedId, null);
  h.tabs.closeTabById("b");
  undo();
  assert.deepEqual(h.counts, ["tabs_moved_to_space", "move_to_space_undone"]);
});

test("a subsequent close permanently invalidates Close All Undo even if the newer archive is deleted", () => {
  const h = harness("ios");
  h.browse.closeAllFromDeck();
  const undo = h.undo();
  const made = tabsState.openTab(h.tabs.currentTabs(), { url: "https://new.example/", origin: "typed", isPrivate: false }, 10, "new");
  h.tabs.useTabs.setState(made.change.data);
  h.tabs.closeTabById("new");
  h.tabs.deleteArchivedTabsById(["new"]);
  undo();
  assert.deepEqual(h.visible(), []);
  assert.deepEqual(h.counts, []);
});

test("deleting part of the archive preserves eligible Close All Undo and the surviving deck order", () => {
  const h = harness("ios");
  h.browse.closeAllFromDeck();
  const undo = h.undo();
  assert.equal(h.tabs.deleteArchivedTabsById(["a"]), 1);
  undo();
  assert.deepEqual(h.visible(), ["d", "c", "b"]);
  assert.equal(h.tabs.currentTabs().selectedId, "b");
  assert.deepEqual(h.counts, ["close_all_undone"]);
});
