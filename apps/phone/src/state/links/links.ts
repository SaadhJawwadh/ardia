import { AppState, Platform } from "react-native";
import { system } from "@ardia/phone-native";
import { downloads } from "../../platform/downloads";
import { addLinkListener, initialLink, type SystemLink } from "../../platform/links";
import { pages } from "../../platform/pages";
import { forgetTabFromAnotherApp, openPage, openPageFromAnotherApp, openSpaces, openTab, reopenArchived, searchFor, showDeck, useBrowse } from "../browse/store";
import { readPreferences, writePreference } from "../store/browserDatabase";
import { browserDatabase } from "../store/database";
import { useOnboarding } from "../onboarding/store";
import { closeFind, closePageMenu, closeReader } from "../page/actions";
import { openDownloadsAlone } from "../page/pageDownloads";
import { settled } from "../pages/store";
import { dismissSearch, presentSearch, searchState } from "../search/store";
import { closeSettings, openSettings } from "../settings/nav";
import { applyInbox, selectProfile } from "../sync/actions";
import { selectedProfileId, syncData } from "../sync/store";
import { canSearchByVoice, closeVoiceSearch, presentVoiceSearch } from "../voice/store";
import { archivedTabById, currentTabs, openNewTab, setIncognito, updateTabById, useTabs } from "../tabs/store";
import { findTab } from "../tabs/tabsState";
import { serialQueue } from "../../lib/serialQueue";
import { countUsage } from "../telemetry/telemetry";
import { heldLinks, holdLink, takeHeldLinks } from "./heldLinks";
import { useBoot } from "../app/bootState";
import { ALL_COVERS, coversToClose, heldAfterOnboarding, keptLinks, linkAction, restoredLinks, replayed, type Cover, type IncomingLink } from "./linkRules";

let started = false;

const CLOSE: Record<Cover, () => void> = {
  tray: dismissSearch,
  voice: closeVoiceSearch,
  sheet: () => useBrowse.setState({ sheet: null }),
  settings: closeSettings,
  pageMenu: closePageMenu,
  reader: closeReader,
  find: closeFind,
};

function close(covers: readonly Cover[]) {
  for (const cover of covers) CLOSE[cover]();
}

function openUrlInSpace(url: string, origin: "link" | "share", fromAnotherApp: boolean, spaceId: string | undefined) {
  if (!spaceId) {
    if (fromAnotherApp) openPageFromAnotherApp(url, origin);
    else openPage(url, origin);
    return;
  }
  if (syncData().status.isEnabled && spaceId !== selectedProfileId()) selectProfile(spaceId);
  const tab = openNewTab({ url, origin, isPrivate: false, profileSyncId: spaceId });
  openTab(tab.id);
}

async function drainSavedShares() {
  const items = await settled(() => system.takeSavedShares(), []);
  if (!items.length) return;
  for (const item of items) {
    const urls = item.urls.filter((url) => /^https?:\/\//i.test(url));
    urls.forEach((url) => {
      openNewTab({
        url,
        title: urls.length === 1 ? item.title : "",
        origin: "share",
        isPrivate: false,
        selecting: false,
        ...(item.spaceId ? { profileSyncId: item.spaceId } : {}),
      });
    });
  }
}

async function run(link: IncomingLink, expired: () => boolean = () => false) {
  const action = linkAction(link, {
    onboarding: useOnboarding.getState().showing,
    syncEnabled: syncData().status.isEnabled,
    canSearchByVoice: canSearchByVoice(),
    sharesAsShare: Platform.OS === "ios",
    tabKind: (id) => {
      const open = findTab(currentTabs(), id);
      if (open) return open.isPrivate ? "private" : "open";
      return archivedTabById(id) ? "archived" : null;
    },
  });
  close(coversToClose(action));
  switch (action.kind) {
    case "hold":
      holdLink(link);
      return;
    case "openUrl":
      setIncognito(false);
      openUrlInSpace(action.url, action.origin, action.fromAnotherApp, action.spaceId);
      return;
    case "openUrls": {
      setIncognito(false);
      const [first, ...rest] = action.urls;
      if (!first) return;
      openUrlInSpace(first, action.origin, action.fromAnotherApp, action.spaceId);
      for (const url of rest) {
        openNewTab({
          url,
          origin: action.origin,
          isPrivate: false,
          selecting: false,
          ...(action.spaceId ? { profileSyncId: action.spaceId } : {}),
        });
      }
      return;
    }
    case "openLocalHtml": {
      setIncognito(false);
      if (action.fromAnotherApp) openPageFromAnotherApp("ardia://local", "link");
      else openPage("ardia://local", "link");
      const id = currentTabs().selectedId;
      if (!id) return;
      if (action.title) updateTabById(id, { title: action.title });
      await settled(() => pages.open(id, { url: "ardia://local", title: action.title, isPrivate: false }), undefined);
      if (expired()) return;
      await settled(() => pages.loadHtml(id, action.html, action.baseUrl), undefined);
      return;
    }
    case "savedShares":
      await drainSavedShares();
      return;
    case "searchNow":
      searchFor(action.query);
      return;
    case "tray": {
      const was = useTabs.getState().incognito;
      if (!setIncognito(action.incognito)) return;
      presentSearch(useBrowse.getState().surface === "start" ? "start" : "page", action.query, was);
      return;
    }
    case "voice": {
      const was = useTabs.getState().incognito;
      setIncognito(false);
      if (!searchState().open) presentSearch(useBrowse.getState().surface === "start" ? "start" : "page", "", was);
      presentVoiceSearch();
      return;
    }
    case "switchTab":
      openTab(action.id);
      return;
    case "restoreTab": {
      const tab = archivedTabById(action.id);
      if (tab) reopenArchived(tab);
      return;
    }
    case "spaces":
      openSpaces();
      return;
    case "syncSettings":
      openSettings({ page: "sync" });
      return;
    case "inbox": {
      const opened = await applyInbox();
      if (opened <= 0 || expired() || useOnboarding.getState().showing) return;
      close(ALL_COVERS);
      void showDeck();
      return;
    }
    case "previewFile":
      if (!(await settled(() => downloads.openNotified(action.id), false)) && !expired()) openDownloadsAlone();
      return;
    case "none":
      return;
  }
}

const LINK_DEADLINE_MS = 8_000;

const inOrder = serialQueue(LINK_DEADLINE_MS, () => countUsage("links_given_up"));

let handOffEpoch = 0;

const epochWhenReceived = new WeakMap<IncomingLink, number>();

const take = (link: IncomingLink, receivedIn = handOffEpoch) => {
  void inOrder((expired) => run(handOffEpoch === receivedIn ? link : replayed(link), expired));
};

let waiting: IncomingLink[] | null = null;

const KEPT_KEY = "links.kept";

const mayKeep = () => {
  const boot = useBoot.getState();
  return !boot.ready && !boot.busy && boot.failures > 0;
};

function quietlyOnDatabase(work: () => void) {
  try {
    work();
  } catch {
    console.log("ardia-links kept links unavailable");
  }
}

export function keepWaitingLinks() {
  const held = waiting;
  if (!held?.length || !mayKeep()) return;
  quietlyOnDatabase(() => writePreference(browserDatabase(), KEPT_KEY, keptLinks(held)));
}
let listening = false;

export function listenForLinks() {
  if (listening) return;
  listening = true;
  AppState.addEventListener("change", (next) => {
    if (next !== "active") handOffEpoch += 1;
    else void inOrder(() => drainSavedShares());
  });
  waiting = [];
  quietlyOnDatabase(() => {
    waiting = [...restoredLinks(readPreferences(browserDatabase())[KEPT_KEY]).map(replayed), ...(waiting ?? [])];
  });
  addLinkListener((link: SystemLink) => {
    handOffEpoch += 1;
    forgetTabFromAnotherApp();
    if (!waiting) {
      take(link);
      return;
    }
    epochWhenReceived.set(link, handOffEpoch);
    waiting.push(link);
    keepWaitingLinks();
  });
}

export function startLinks() {
  if (started) return;
  started = true;
  listenForLinks();
  void settled(() => initialLink(), null).then((link) => {
    const waitedThroughFailure = useBoot.getState().failures > 0 ? replayed : (waited: IncomingLink) => waited;
    if (link) take(waitedThroughFailure(link), 0);
    const queued = waiting ?? [];
    waiting = null;
    if (queued.length) quietlyOnDatabase(() => writePreference(browserDatabase(), KEPT_KEY, null));
    for (const later of queued) take(waitedThroughFailure(later), epochWhenReceived.get(later));
    void inOrder(() => drainSavedShares());
  });
  useOnboarding.subscribe((state) => {
    if (state.showing || !heldLinks().length) return;
    for (const link of heldAfterOnboarding(takeHeldLinks()).map(replayed)) void inOrder((expired) => run(link, expired));
  });
}
