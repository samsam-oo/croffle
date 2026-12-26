import { isTauri } from "@tauri-apps/api/core";

import { appleNotifications, inMacApp } from "../../appleNotifications";
import { browserPushSupported, disableBrowserPush } from "../../browserPush";
import { inIosApp } from "../../ios";
import { setNotifications } from "./api";

export type NotificationPlatform =
  "ios" | "mac" | "web" | "tab" | "unsupported";

/** Native shells never use browser push. Even loopback HTTP is tab-only. */
export function notificationPlatform(): NotificationPlatform {
  if (inIosApp()) return "ios";
  if (inMacApp()) return "mac";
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
    case "ios":
    case "mac":
      void appleNotifications("disable", "");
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
