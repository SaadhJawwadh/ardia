import { Platform } from "react-native";
import { create } from "zustand";
import { logins, type LoginsState } from "../../platform/logins";
import { settled } from "../pages/store";
import { latestWins, passwordsAfterRefresh, passwordsLeftAfterStop, passwordsOffered, passwordsStillOnPhone, type PasskeysState } from "../../lib/passwords";
import { useSyncEnabled } from "../sync/hooks";

export const usePasswords = create<{ state: LoginsState | null; passkeys: PasskeysState | null; leftByStop: boolean }>()(() => ({
  state: null,
  passkeys: null,
  leftByStop: false,
}));

const writes = latestWins<LoginsState>((state) => usePasswords.setState((s) => passwordsAfterRefresh(s, state)));
const passkeysWrites = latestWins<PasskeysState>((passkeys) => usePasswords.setState({ passkeys }));

export const passwordsState = () => usePasswords.getState().state;

export const passkeysState = () => usePasswords.getState().passkeys;

export const usePasswordsStillOnPhone = () => usePasswords((s) => passwordsStillOnPhone(s.state, s.leftByStop));

export async function noteStopSyncing(removed: unknown) {
  usePasswords.setState({ leftByStop: passwordsLeftAfterStop(removed) });
  await refreshPasswords();
}

export async function removePasswordsFromPhone(): Promise<LoginsState | null> {
  const state = await settled(() => logins.removeFromPhone(), null);
  if (state) writes.pushed(state);
  return state;
}

export function usePasswordsOffered() {
  const state = usePasswords((s) => s.state);
  return passwordsOffered(state, useSyncEnabled(), Platform.OS === "ios" ? "ios" : "android");
}

export async function refreshPasskeys(): Promise<PasskeysState | null> {
  return passkeysWrites.read(() => settled(() => logins.passkeysState(), null));
}

export async function refreshPasswords(): Promise<LoginsState | null> {
  const [state] = await Promise.all([writes.read(() => settled(() => logins.state(), null)), refreshPasskeys()]);
  return state;
}

let watching: { remove(): void }[] = [];

export function watchPasswords() {
  if (watching.length) return;
  watching = [
    logins.onChange((state) => writes.pushed(state)),
    logins.onPasskeysChange((passkeys) => passkeysWrites.pushed(passkeys)),
  ];
  void refreshPasswords();
}

export async function setPasswordsFill(on: boolean): Promise<LoginsState | null> {
  const state = await settled(() => logins.setEnabled(on), null);
  if (state) writes.pushed(state);
  return state;
}

export async function setPasskeysEnabled(enabled: boolean): Promise<PasskeysState | null> {
  const next = await settled(() => logins.setPasskeysEnabled(enabled), null);
  if (next) passkeysWrites.pushed(next);
  return next;
}

export async function openAutoFillSettings(): Promise<boolean> {
  return settled(() => logins.openProviderSettings(), false);
}
