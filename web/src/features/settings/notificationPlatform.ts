import { isTauri } from "@tauri-apps/api/core";

import { browserPushSupported, disableBrowserPush } from "../../browserPush";
import {
  nativeNotificationPlatform,
  nativeNotifications,
  type NativeNotificationPlatform,
} from "../../nativeNotifications";
import { setNotifications } from "./api";

export type NotificationPlatform =
  NativeNotificationPlatform | "web" | "tab" | "unsupported";

/** Native shells never use browser push. Even loopback HTTP is tab-only. */
export function notificationPlatform(): NotificationPlatform {
  const native = nativeNotificationPlatform();
  if (native !== null) return native;
  if (isTauri()) return "unsupported";
  return window.location.protocol === "https:" ? "web" : "tab";
}

export const TAB_NOTIFICATIONS = "croffle.tab-notifications";

export function tabNotificationsOn(): boolean {
  try {
    return localStorage.getItem(TAB_NOTIFICATIONS) === "true";
  } catch {
    return false;
  }
}

export function saveTabNotifications(on: boolean): void {
  try {
    if (on) localStorage.setItem(TAB_NOTIFICATIONS, "true");
    else localStorage.removeItem(TAB_NOTIFICATIONS);
  } catch {
    // Without storage the choice still applies for this page load.
  }
}

/**
 * End notifications before forgetting a pairing. An empty key means that
 * storage was read successfully but no pairing remains. Neither end should
 * have to wait for the other, or prevent the key from being cleared.
 */
export function disconnectNotifications(key: string, revoked = false): void {
  switch (notificationPlatform()) {
    case "android":
    case "ios":
    case "mac":
      void nativeNotifications("disable", "");
      if (key !== "" && !revoked) {
        setNotifications(key, null).catch(() => undefined);
      }
      break;
    case "web":
      if (browserPushSupported()) {
        disableBrowserPush(key).catch(() => undefined);
      }
      break;
    case "tab":
      saveTabNotifications(false);
      break;
    case "unsupported":
      break;
  }
}
