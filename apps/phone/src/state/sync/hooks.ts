import { useMemo } from "react";
import { lookForApp, type PresetSpec, type ProfileLook } from "../../lib/profileLook";
import { usePreferences } from "../settings/store";
import { useCustomTheme } from "../settings/themeDraft";
import { useTab } from "../tabs/hooks";
import { isSyncableUrl } from "../tabs/tabModels";
import { isPinnedOnMac, pinsOnTheirWay } from "./spaces";
import { shownSpace, useSync } from "./store";
import { isSyncConnected, sendReceivers } from "./syncRules";

export const useSyncStatus = () => useSync((s) => s.status);

export const useSyncView = () => useSync((s) => s.view);

export const useSyncAvailable = () => useSync((s) => s.available);

export const useSyncEnabled = () => useSync((s) => s.status.isEnabled);

export const useSyncConnected = () => useSync((s) => isSyncConnected(s.status));

export function useSelectedProfile() {
  return useSync(shownSpace);
}

export function useLook(presets: readonly PresetSpec[], fallback: string): ProfileLook {
  const choice = usePreferences((p) => p.colorChoice);
  const custom = useCustomTheme();
  const enabled = useSyncEnabled();
  const profile = useSelectedProfile();
  return useMemo(() => lookForApp(choice, enabled, profile, presets, fallback, custom), [choice, enabled, profile, presets, fallback, custom]);
}

export function useSendTargets(tabId: string) {
  const tab = useTab(tabId);
  const status = useSyncStatus();
  const view = useSyncView();
  const profile = useSelectedProfile();
  if (!tab || tab.isPrivate || !status.isEnabled || !isSyncableUrl(tab.url)) return [];
  return sendReceivers(view, tab.profileSyncId ?? profile?.syncId ?? null);
}

export function useIsPinned(tabId: string) {
  const tab = useTab(tabId);
  const profile = useSelectedProfile();
  const sentHere = useSync((s) => s.pinsOnTheirWay);
  const view = useSyncView();
  return Boolean(tab && profile && isPinnedOnMac(profile, tab.url, pinsOnTheirWay(view, sentHere)));
}
