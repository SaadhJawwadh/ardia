import { requireOptionalNativeModule } from "expo-modules-core";
import type { Subscription } from "./pageTypes";

export type NetworkEvent = { online: boolean; watchId?: string };

type NetworkNative = {
  isOnline(): boolean;
  watch?(): string;
  unwatch?(watchId: string): void;
  addListener(eventName: "onNetwork", listener: (event: NetworkEvent) => void): Subscription;
};

const native = requireOptionalNativeModule<NetworkNative>("ArdiaPhoneNetwork");

function addListener(listener: (event: NetworkEvent) => void): Subscription {
  if (!native) return { remove() {} };
  let active = true;
  let watchId: string | undefined;
  const subscription = native.addListener("onNetwork", (event) => {
    if (!active || (native.watch && (watchId === undefined || event.watchId !== watchId))) return;
    listener(event);
  });
  watchId = native.watch?.();
  return {
    remove() {
      if (!active) return;
      active = false;
      if (watchId !== undefined) native.unwatch?.(watchId);
      subscription.remove();
    },
  };
}

export const network = {
  isOnline: (): boolean => (native ? native.isOnline() : true),
  addOnlineAgainListener: (listener: () => void): Subscription =>
    addListener((event) => event.online && listener()),
  addListener,
};
