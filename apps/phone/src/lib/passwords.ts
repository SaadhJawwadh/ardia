export type PasswordsState = { supported: boolean; providerEnabled: boolean; count: number; needsScreenLock?: boolean; lockUnavailable?: boolean; leftOnPhone?: boolean; offNotSaved?: boolean; saveFailed?: boolean };

export const PASSWORDS_MIRRORED_BUCKETS = ["0", "1-10", "11-100", "101-1000", "1000+"] as const;

export type PasswordsMirroredBucket = (typeof PASSWORDS_MIRRORED_BUCKETS)[number];

export function passwordsMirroredBucket(count: number): PasswordsMirroredBucket {
  if (!Number.isFinite(count) || count < 1) return "0";
  if (count <= 10) return "1-10";
  if (count <= 100) return "11-100";
  if (count <= 1000) return "101-1000";
  return "1000+";
}

export const passwordsOffered = (state: PasswordsState | null, syncEnabled: boolean, platform: "android" | "ios" = "ios") =>
  platform === "android" || (syncEnabled && state?.supported === true);

export type PasskeysState = {
  enabled: boolean;
  supported: boolean;
  credentialManagerAvailable: boolean;
  hasSetOriginPermission: boolean;
  entitled: boolean;
  webViewProvider: string | null;
};

export type PasskeysReadinessStatus = "loading" | "ready" | "disabled" | "unsupportedOs" | "needsWebViewUpdate" | "needsPermission" | "pending";

export type PasskeysReadiness = {
  status: PasskeysReadinessStatus;
  badge: string;
  tone: "ready" | "neutral" | "warning";
  summary: string;
  guidance: string;
  providerLabel: string | null;
};

export const PASSKEYS_COPY = {
  section: "Passkeys",
  toggle: "Use Passkeys in Ardia",
  statusLabel: "Passkey Status",
  providerPrefix: "WebView",
  manageProviders: "Open Password & Passkey Settings",
  manageProvidersDetail: "Choose which passkey or password manager answers requests on this phone.",
  footerReady: "Sites can create and sign in with passkeys through Android’s Credential Manager. Choose your passkey manager in Android settings; providers must also allow Ardia.",
} as const;

export function passkeysReadiness(state: PasskeysState | null): PasskeysReadiness {
  if (!state) {
    return {
      status: "loading",
      badge: "Checking…",
      tone: "neutral",
      summary: "Checking passkey support on this phone.",
      guidance: PASSKEYS_COPY.footerReady,
      providerLabel: null,
    };
  }
  const providerLabel = state.webViewProvider;
  if (!state.enabled) {
    return {
      status: "disabled",
      badge: "Off",
      tone: "neutral",
      summary: "Passkeys in Ardia are turned off.",
      guidance: "Turn on Use Passkeys in Ardia to let websites create and use passkeys with your Android credential provider.",
      providerLabel,
    };
  }
  if (!state.credentialManagerAvailable) {
    return {
      status: "unsupportedOs",
      badge: "Android 14+ needed",
      tone: "warning",
      summary: "Passkeys require Android 14 or newer.",
      guidance: "Update Android to version 14 or newer to use Credential Manager passkeys in Ardia.",
      providerLabel,
    };
  }
  if (!state.supported) {
    return {
      status: "needsWebViewUpdate",
      badge: "Update WebView",
      tone: "warning",
      summary: "Update Android System WebView to support passkeys.",
      guidance: "Update Android System WebView or Chrome in Google Play, then select a passkey provider in Android’s Password & Passkey settings.",
      providerLabel,
    };
  }
  if (!state.hasSetOriginPermission) {
    return {
      status: "needsPermission",
      badge: "Setup needed",
      tone: "warning",
      summary: "Ardia cannot pass website origins to Credential Manager.",
      guidance: "Install an official Ardia build with Credential Manager origin permission and choose a provider in Android settings.",
      providerLabel,
    };
  }
  if (!state.entitled) {
    return {
      status: "pending",
      badge: "Setup needed",
      tone: "warning",
      summary: "Open a web page to activate passkeys, or update Android System WebView.",
      guidance: "Open any site in a tab to verify WebView browser passkey mode, and make sure a passkey provider is enabled in Android settings.",
      providerLabel,
    };
  }
  return {
    status: "ready",
    badge: "Ready",
    tone: "ready",
    summary: "Websites can request passkeys through Credential Manager.",
    guidance: PASSKEYS_COPY.footerReady,
    providerLabel,
  };
}

export const passwordsRowTitle = (platform: "android" | "ios") => (platform === "android" ? "Passwords & Passkeys" : "Passwords");

export const passwordsLeftAfterStop = (removed: unknown) => removed === false;

export const passwordsLeftByStopAfter = (leftByStop: boolean, state: PasswordsState | null) => leftByStop && (state === null || state.leftOnPhone === true);

export const passwordsAfterRefresh = <State extends PasswordsState>(previous: { state: State | null; leftByStop: boolean }, read: State | null) =>
  read ? { state: read, leftByStop: passwordsLeftByStopAfter(previous.leftByStop, read) } : previous;

export const passwordsStillOnPhone = (state: PasswordsState | null, leftByStop = false) => leftByStop || state?.leftOnPhone === true;

export type PasswordsLeftCopy = { title: string; footer: string; action: string };

export function passwordsLeftCopy(platform: "android" | "ios"): PasswordsLeftCopy {
  return platform === "ios"
    ? { title: "Passwords Are Still on This iPhone", footer: "Ardia couldn’t remove your Mac’s passwords from this iPhone. Try again to remove them.", action: "Remove Passwords" }
    : { title: "Passwords Are Still on This Phone", footer: "Ardia couldn’t remove your desktop’s passwords from this phone. Removing them also turns off filling passwords from your desktop.", action: "Remove Passwords" };
}

export type PasswordsCopy = { title: string; autofill: string; on: string; off: string; footerOff: string; footerOn: string };

export function passwordsCopy(platform: "android" | "ios"): PasswordsCopy {
  const common = { title: passwordsRowTitle(platform), autofill: "AutoFill Passwords", on: "On", off: "Off" };
  return platform === "ios"
    ? { ...common, autofill: "Fill Passwords from Your Mac", footerOff: "Fills passwords saved on your Mac into Ardia’s tabs after Face ID or your passcode. Choose Fill Password in the page menu to use a saved login.", footerOn: "Passwords from every profile you sync fill only in Ardia’s tabs, private ones too, after Face ID or your passcode. Choose Fill Password in the page menu." }
    : {
        ...common,
        autofill: "Fill Passwords from Your Desktop",
        footerOff: "Fills passwords saved on your desktop into Ardia’s tabs, after your fingerprint, face or screen lock. Other apps and browsers keep their own AutoFill.",
        footerOn: "Passwords from every synced profile on your desktop fill in Ardia’s tabs, private ones too, after your fingerprint, face or screen lock. Ardia never offers them to other apps.",
      };
}

export function passwordsReadyLine(state: PasswordsState, platform: "android" | "ios" = "ios"): string {
  if (platform === "android") {
    if (state.leftOnPhone) return "Passwords are still on this phone. Remove them below.";
    if (state.saveFailed) return "Ardia couldn’t save this setting, so filling is still off. Try again.";
    if (state.offNotSaved) return "Ardia couldn’t save this setting. Passwords stay off, and Ardia keeps trying to save it.";
    if (state.needsScreenLock) return "Set a screen lock on this phone to fill passwords.";
    if (state.lockUnavailable) return "Your fingerprint and screen lock can’t be checked right now. Try again later.";
    if (!state.providerEnabled) return "Fills only in Ardia’s own tabs.";
    if (state.count === 0) return "No passwords from your desktop yet.";
    return state.count === 1 ? "1 password from your desktop is ready." : `${state.count.toLocaleString("en-US")} passwords from your desktop are ready.`;
  }
  if (state.leftOnPhone) return "Passwords are still on this iPhone. Remove them in Sync settings.";
  if (state.saveFailed) return "Ardia couldn’t save this setting, so filling is still off. Try again.";
  if (state.offNotSaved) return "Ardia couldn’t save this setting. Passwords stay off, and Ardia keeps trying to save it.";
  if (state.needsScreenLock) return "Set a passcode on this iPhone to fill passwords.";
  if (state.lockUnavailable) return "Face ID and your passcode can’t be checked right now. Try again later.";
  if (!state.providerEnabled) return "Fills only in Ardia’s own tabs.";
  if (state.count === 0) return "No passwords from your Mac yet.";
  return state.count === 1 ? "1 password from your Mac is ready." : `${state.count.toLocaleString("en-US")} passwords from your Mac are ready.`;
}

export const passwordsTelemetry = (state: PasswordsState | null, syncEnabled: boolean) =>
  syncEnabled && state?.supported ? { passwords_mirrored_bucket: passwordsMirroredBucket(state.providerEnabled ? state.count : 0), autofill_provider_enabled: state.providerEnabled } : {};

export function latestWins<T>(set: (value: T) => void) {
  let version = 0;
  return {
    pushed(value: T) {
      version += 1;
      set(value);
    },
    async read(load: () => Promise<T | null>): Promise<T | null> {
      const started = version;
      const value = await load();
      if (value !== null && version === started) {
        version += 1;
        set(value);
      }
      return value;
    },
  };
}

export function whenSettled<T>(read: () => T, settled: (value: T) => boolean, subscribe: (listener: () => void) => () => void, within: number): Promise<T> {
  return new Promise((resolve) => {
    if (settled(read())) return resolve(read());
    let done = false;
    let stop = () => {};
    const finish = () => {
      if (done) return;
      done = true;
      stop();
      clearTimeout(timer);
      resolve(read());
    };
    const timer = setTimeout(finish, within);
    stop = subscribe(() => {
      if (settled(read())) finish();
    });
  });
}
