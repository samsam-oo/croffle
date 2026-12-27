import { invoke } from "@tauri-apps/api/core";

import { inAndroidApp } from "./android";
import type { NotificationResponse } from "./features/settings/notificationReply";
import { inIosApp } from "./ios";
import {
  isRequestId,
  notificationTarget,
  type NotificationAlert,
  type NotificationTarget,
} from "./liveNotifications";
import { inWindowsApp } from "./windows";

export function inMacApp(): boolean {
  return document.documentElement.dataset["croffleMac"] === "true";
}

const COMMAND = {
  android: "android_notifications",
  ios: "ios_notifications",
  mac: "macos_notifications",
};

export type NativeNotificationPlatform = keyof typeof COMMAND | "windows";

export function nativeNotificationPlatform(): NativeNotificationPlatform | null {
  if (inAndroidApp()) return "android";
  if (inIosApp()) return "ios";
  if (inWindowsApp()) return "windows";
  return inMacApp() ? "mac" : null;
}

export type NotificationsFault =
  "denied" | "mismatch" | "unavailable" | "unsupported";

export type NotificationsAnswer =
  | {
      readonly token: string | null;
      readonly local?: true;
      readonly httpPreview?: true;
    }
  | { readonly fault: NotificationsFault };

/** The gateway's send token, never a push or revoke token. */
const SEND_TOKEN = /^s1\.[A-Za-z0-9_-]{64,6144}$/;

function fault(error: unknown): NotificationsFault {
  return error === "denied" || error === "mismatch" || error === "unavailable"
    ? error
    : "unsupported";
}

/**
 * Only `enable` may ask for permission. `sync` checks the registration;
 * `renew` replaces it when the engine no longer has a usable token. A Mac
 * without a gateway can still opt in to local alerts. `disable` interrupts
 * registration and turns it off here even if revocation has to wait.
 */
export async function nativeNotifications(
  action: "enable" | "disable" | "sync" | "renew",
  gateway: string,
): Promise<NotificationsAnswer> {
  const platform = nativeNotificationPlatform();
  if (platform === null || platform === "windows")
    return { fault: "unsupported" };
  let answer: unknown;
  try {
    answer = await invoke<unknown>(COMMAND[platform], { action, gateway });
  } catch (error) {
    return { fault: fault(error) };
  }
  if (
    typeof answer !== "object" ||
    answer === null ||
    !("send_token" in answer)
  ) {
    return { fault: "unsupported" };
  }
  const token = answer.send_token;
  if (token === null) {
    return platform === "mac" && "local" in answer && answer.local === true
      ? { token, local: true }
      : { token };
  }
  if (typeof token !== "string" || !SEND_TOKEN.test(token)) {
    return { fault: "unsupported" };
  }
  // The Apple apps check the engine origin again in notification_key.
  return (platform === "ios" || platform === "mac") &&
    "http_preview" in answer &&
    answer.http_preview === true
    ? { token, httpPreview: true }
    : { token };
}

/** Windows has no push registration. Its local choice belongs to one pairing. */
export async function windowsNotifications(
  action: "enable" | "sync" | "disable",
  binding?: string,
): Promise<boolean | NotificationsFault> {
  try {
    const enabled = await invoke<unknown>("windows_notifications", {
      action,
      binding,
    });
    return typeof enabled === "boolean" ? enabled : "unsupported";
  } catch (error) {
    return fault(error);
  }
}

// One icon per app, even across a change of pairing. Keep only the latest
// total while the shell is busy, including a clear on disconnect.
let pendingCount: number | null = null;
let writingCount = false;

export function setUnreadCount(count: number): void {
  pendingCount = Math.min(count, 0xffff_ffff);
  if (writingCount) return;
  writingCount = true;
  queueMicrotask(() => {
    void writeUnreadCount();
  });
}

async function writeUnreadCount(): Promise<void> {
  while (pendingCount !== null) {
    const count = pendingCount;
    pendingCount = null;
    try {
      await invoke("set_unread_count", { count });
    } catch {
      // Older shells lack this command. Badges never gate notifications.
    }
  }
  writingCount = false;
}

/** Look up the pairing only on origins where the app can share its key. */
export async function notificationKey(
  getBinding: () => Promise<string | null>,
  httpPreview?: true,
): Promise<string | null> {
  if (
    location.protocol !== "https:" &&
    !(
      location.protocol === "http:" &&
      (httpPreview === true ||
        /^(?:localhost|127(?:\.\d{1,3}){3}|\[::1\])$/.test(location.hostname))
    )
  ) {
    return null;
  }
  try {
    const binding = await getBinding();
    if (binding === null) return null;
    const key = await invoke<unknown>("notification_key", { binding });
    return typeof key === "string" && /^[a-f0-9]{64}$/.test(key) ? key : null;
  } catch {
    return null;
  }
}

/** What a system notification can send: text or a yes or no, never an option. */
export type NativeResponse = Exclude<
  NotificationResponse,
  { readonly option: string }
>;

export interface TakenNotification {
  readonly target: NotificationTarget;
  /** Absent for a click; null for a response that cannot be read. */
  readonly response?: NativeResponse | null;
}

function nativeResponse(value: unknown): NativeResponse | null {
  if (typeof value !== "object" || value === null || !("type" in value)) {
    return null;
  }
  const text =
    "text" in value && typeof value.text === "string" ? value.text : null;
  if (value.type === "reply") {
    return text === null ? null : { type: "reply", text };
  }
  if (
    value.type !== "answer" ||
    !("request_id" in value) ||
    !isRequestId(value.request_id)
  ) {
    return null;
  }
  const answer = { type: "answer", request_id: value.request_id } as const;
  const flag =
    "value" in value && typeof value.value === "boolean" ? value.value : null;
  if (text !== null) return flag === null ? { ...answer, text } : null;
  return flag === null ? null : { ...answer, value: flag };
}

/**
 * Takes the oldest click or response that waits in the app, or null. Only
 * this command supplies them; DOM events just wake us.
 */
export async function takeNativeNotification(
  platform: NativeNotificationPlatform,
): Promise<TakenNotification | null> {
  let taken: unknown;
  try {
    taken = await invoke<unknown>("notification_open");
  } catch {
    return null;
  }
  const target = notificationTarget(taken);
  if (target === null) return null;
  const { response } = taken as { readonly response?: unknown };
  return platform !== "mac" ||
    response === undefined ||
    target.session_id === "inbox"
    ? { target }
    : { target, response: nativeResponse(response) };
}

/** A live desktop alert never requests permission. */
export async function notifyDesktop({
  session_id: sessionId,
  ...alert
}: NotificationAlert): Promise<NotificationsFault | null> {
  try {
    // Without `scheduled` and `question` unless the alert has them.
    await invoke(inWindowsApp() ? "windows_notify" : "macos_notify", {
      ...alert,
      sessionId,
    });
    return null;
  } catch (error) {
    return fault(error);
  }
}
