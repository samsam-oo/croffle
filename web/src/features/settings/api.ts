/** Telemetry and notification RPCs, with bounded replies and exact field checks. */

import {
  CHANNEL_APPROVALS,
  isBinding,
  isRequestId,
  notificationTarget,
  type NotificationAlert,
  type NotificationQuestion,
} from "../../liveNotifications";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { invoke } from "../connection/domainRpc";
import { RpcError } from "../connection/rpc";

/** Largest response body read, including a bounded notification preview. */
const MAX_BODY_CHARS = 4096;

export interface TelemetryState {
  enabled: boolean;
  asked: boolean;
  /** Whether the engine has a report endpoint at all. */
  configured: boolean;
}

/** What the engine knows of the notifications of the device that asks. */
export interface NotificationsState {
  /** Origin of the notification gateway, or null when the engine has none. */
  readonly gateway: string | null;
  /** Whether the engine holds a send token for this device. */
  readonly enabled: boolean;
  /** Whether the engine can send a test; an older one says nothing of it. */
  readonly test: boolean;
  /**
   * What became of this device's last test. Null while it is on its way or
   * without a recent one.
   */
  readonly tested: TestPush | null;
}

/** What became of a test push. None says that this device showed it. */
export type TestPush =
  | {
      /** `generic`: sent, but this device cannot show the text of the test. */
      readonly result:
        | "sent"
        | "generic"
        | "not_configured"
        | "not_enabled"
        | "gone"
        | "refused"
        | "unavailable";
    }
  | { readonly result: "too_soon"; readonly seconds: number };

export type ReportKind = "app_open" | "app_crash";

/** A refused or failed request; `code` is the engine's error code. */
export class ServiceError extends Error {
  readonly code: string;

  constructor(code: string) {
    super(code);
    this.name = "ServiceError";
    this.code = code;
  }
}

function record(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new ServiceError("invalid");
  }
  return value as Record<string, unknown>;
}

function fields(raw: string): Record<string, unknown> {
  return record(JSON.parse(raw));
}

function flag(value: unknown): boolean {
  if (typeof value !== "boolean") {
    throw new ServiceError("invalid");
  }
  return value;
}

async function request(
  method: RpcMethod,
  key: string,
  body?: Record<string, string | number | boolean | null>,
): Promise<Record<string, unknown>> {
  // Up to 4096 per-conversation overrides.
  const alerts =
    method === RpcMethod.ALERT_POLICY_GET ||
    method === RpcMethod.ALERT_POLICY_SET;
  const limit = alerts ? 256 * 1024 : MAX_BODY_CHARS;
  const response = await invoke(key, method, {
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    maxBytes: limit,
    // The engine first gives the user time to leave a phone app.
    ...(method === RpcMethod.NOTIFICATION_TEST ? { timeoutMs: 30_000 } : {}),
    ...(alerts ||
    method === RpcMethod.AUTO_ORGANIZE_GET ||
    method === RpcMethod.AUTO_ORGANIZE_SET ||
    method === RpcMethod.SECURITY_NOTIFICATIONS_GET ||
    method === RpcMethod.SECURITY_NOTIFICATIONS_SET
      ? { timeoutMs: 10_000 }
      : {}),
  }).catch((error: unknown) => {
    if (error instanceof RpcError) throw new ServiceError(error.code);
    throw error;
  });
  const { raw } = response;
  if (raw.length > limit || response.mime !== "") {
    throw new ServiceError("invalid");
  }
  if (response.status < 200 || response.status >= 300) {
    let code = "unavailable";
    try {
      const error = fields(raw)["error"];
      if (typeof error === "string" && /^[a-z][a-z0-9_]{0,63}$/.test(error)) {
        code = error;
      }
    } catch {
      // Never expose a malformed engine error body.
    }
    throw new ServiceError(code);
  }
  try {
    return fields(raw);
  } catch {
    throw new ServiceError("invalid");
  }
}

function telemetry(value: Record<string, unknown>): TelemetryState {
  return {
    enabled: flag(value["enabled"]),
    asked: flag(value["asked"]),
    configured: flag(value["configured"]),
  };
}

function notifications(value: Record<string, unknown>): NotificationsState {
  const gateway = value["gateway"];
  if (gateway !== null && typeof gateway !== "string") {
    throw new ServiceError("invalid");
  }
  return {
    gateway,
    enabled: flag(value["enabled"]),
    test: value["test"] === true,
    tested:
      value["tested"] === undefined ? null : testPush(record(value["tested"])),
  };
}

function testPush(value: Record<string, unknown>): TestPush {
  const { result } = value;
  switch (result) {
    case "sent":
      return { result: flag(value["generic"]) ? "generic" : "sent" };
    case "not_configured":
    case "not_enabled":
    case "gone":
    case "refused":
    case "unavailable":
      return { result };
    case "too_soon": {
      const seconds = value["retry_after"];
      if (
        typeof seconds !== "number" ||
        !Number.isSafeInteger(seconds) ||
        seconds < 1
      )
        break;
      return { result, seconds };
    }
  }
  throw new ServiceError("invalid");
}

export async function getTelemetry(key: string): Promise<TelemetryState> {
  return telemetry(await request(RpcMethod.TELEMETRY_GET, key));
}

/**
 * Stores the choice and returns the engine's stored one. `first` answers the
 * first-use question, which the engine ignores once any device answered.
 */
export async function setTelemetry(
  key: string,
  enabled: boolean,
  first: boolean,
): Promise<TelemetryState> {
  return telemetry(
    await request(
      RpcMethod.TELEMETRY_SET,
      key,
      first ? { enabled, first } : { enabled },
    ),
  );
}

/**
 * Whether chats that connected apps start, and work bots give each other, are
 * hidden from the chat list unless they ask otherwise. With `hide` it stores
 * that choice first.
 */
export async function hiddenByDefault(
  key: string,
  hide?: boolean,
): Promise<boolean> {
  const value = await (hide === undefined
    ? request(RpcMethod.HIDDEN_CHATS_GET, key)
    : request(RpcMethod.HIDDEN_CHATS_CHANGE, key, { by_default: hide }));
  return flag(value["by_default"]);
}

/** Account-wide automatic filing; the server supplies the default. */
export async function autoOrganize(
  key: string,
  enabled?: boolean,
): Promise<boolean> {
  const value = await request(
    enabled === undefined
      ? RpcMethod.AUTO_ORGANIZE_GET
      : RpcMethod.AUTO_ORGANIZE_SET,
    key,
    enabled === undefined ? undefined : { enabled },
  );
  return flag(value["enabled"]);
}

/** Key-read alerts do not change this device's notification registration. */
export async function securityNotifications(
  key: string,
  enabled?: boolean,
): Promise<boolean> {
  const value = await request(
    enabled === undefined
      ? RpcMethod.SECURITY_NOTIFICATIONS_GET
      : RpcMethod.SECURITY_NOTIFICATIONS_SET,
    key,
    enabled === undefined ? undefined : { enabled },
  );
  return flag(value["enabled"]);
}

/** Sends one fixed report kind and nothing else; the reply is not needed. */
export async function report(key: string, kind: ReportKind): Promise<void> {
  await request(RpcMethod.TELEMETRY_REPORT, key, { kind });
}

export async function getNotifications(
  key: string,
): Promise<NotificationsState> {
  return notifications(await request(RpcMethod.NOTIFICATIONS_GET, key));
}

/**
 * Hands the engine the token it sends this device's notifications with, or
 * with null makes it forget the one it has.
 */
export async function setNotifications(
  key: string,
  sendToken: string | null,
  previewKey: string | null = null,
  pushOnly = false,
): Promise<NotificationsState> {
  return notifications(
    await request(RpcMethod.NOTIFICATIONS_SET, key, {
      send_token: sendToken,
      ...(sendToken !== null && pushOnly ? { push_only: true } : {}),
      ...(sendToken !== null && previewKey !== null
        ? { preview_key: previewKey }
        : {}),
    }),
  );
}

/**
 * Has the engine push one test to this device, by Web Push or through the
 * gateway. Only for an engine whose `NotificationsState` offers it: another
 * one ends the connection over a method it does not know.
 */
export async function testNotification(
  key: string,
  web: boolean,
): Promise<TestPush> {
  return testPush(await request(RpcMethod.NOTIFICATION_TEST, key, { web }));
}

type Mode = "always" | "muted";

/** Minutes without input on a computer before phones get alerts again. */
export const PHONE_AFTER = [1, 3, 5, 10] as const;

export interface AlertPreferences {
  readonly important: boolean;
  readonly replies: boolean;
  readonly scheduled: boolean;
  /** One setting for all devices, unlike the others. */
  readonly phone_after: (typeof PHONE_AFTER)[number];
  readonly chats: ReadonlyMap<string, Mode>;
}

export type AlertChange =
  | Partial<Pick<AlertPreferences, "important" | "replies" | "scheduled">>
  | Pick<AlertPreferences, "phone_after">
  | { readonly chat: string; readonly mode: Mode | "default" }
  | { readonly legacy: boolean };

interface AlertListener {
  readonly key: string;
  readonly accept: (value: AlertPreferences) => void;
  write: number;
}

const alertListeners = new Set<AlertListener>();
let alertWrite = 0;

/** Confirmed local writes, including a device's legacy opt-in migration. */
export function subscribeAlertPreferences(
  key: string,
  accept: (value: AlertPreferences) => void,
): () => void {
  const listener: AlertListener = { key, accept, write: 0 };
  alertListeners.add(listener);
  return () => {
    alertListeners.delete(listener);
  };
}

export async function alertPreferences(
  key: string,
  change?: AlertChange,
): Promise<AlertPreferences> {
  const write = change === undefined ? 0 : ++alertWrite;
  if (write !== 0) {
    for (const listener of alertListeners) {
      if (listener.key === key) listener.write = write;
    }
  }
  const value = await request(
    change === undefined
      ? RpcMethod.ALERT_POLICY_GET
      : RpcMethod.ALERT_POLICY_SET,
    key,
    change,
  );
  const entries = value["chats"];
  if (
    entries === null ||
    typeof entries !== "object" ||
    Array.isArray(entries)
  ) {
    throw new ServiceError("invalid");
  }
  const chats = new Map<string, Mode>();
  for (const [chat, mode] of Object.entries(
    entries as Record<string, unknown>,
  )) {
    if (
      !/^(?:chat:[1-9]\d{0,18}|room:[a-f0-9]{32})$/.test(chat) ||
      (mode !== "always" && mode !== "muted")
    )
      throw new ServiceError("invalid");
    chats.set(chat, mode);
  }
  const phoneAfter = PHONE_AFTER.find((n) => n === value["phone_after"]);
  if (phoneAfter === undefined) throw new ServiceError("invalid");
  const preferences: AlertPreferences = {
    important: flag(value["important"]),
    replies: flag(value["replies"]),
    scheduled: flag(value["scheduled"]),
    phone_after: phoneAfter,
    chats,
  };
  if (write !== 0) {
    for (const listener of alertListeners) {
      if (listener.key === key && listener.write <= write) {
        listener.write = write;
        listener.accept(preferences);
      }
    }
  }
  return preferences;
}

export async function setAlertView(
  key: string,
  tab: string,
  view: string | null,
): Promise<void> {
  await request(RpcMethod.ALERT_POLICY_SET, key, { tab, view });
}

/** Someone used this device `ago` ms ago, looking at `view` unless null. */
export async function reportInput(
  key: string,
  ago: number,
  view: string | null,
  computer: boolean,
): Promise<void> {
  await request(RpcMethod.ALERT_POLICY_SET, key, {
    input_ms_ago: ago,
    view,
    computer,
  });
}

export async function notificationBinding(key: string): Promise<string> {
  const { binding } = await request(RpcMethod.NOTIFICATION_BINDING, key);
  if (!isBinding(binding)) throw new ServiceError("invalid");
  return binding;
}

function notificationQuestion(value: unknown): NotificationQuestion {
  if (
    typeof value !== "object" ||
    value === null ||
    !("request_id" in value) ||
    !isRequestId(value.request_id) ||
    !("mode" in value) ||
    (value.mode !== "text" &&
      value.mode !== "boolean" &&
      value.mode !== "choice")
  ) {
    throw new ServiceError("invalid");
  }
  return { request_id: value.request_id, mode: value.mode };
}

/** The engine alone renders the content, including for an image-only reply. */
export async function notificationPreview(
  key: string,
  source: bigint | string,
): Promise<NotificationAlert> {
  const value = await request(
    RpcMethod.NOTIFICATION_PREVIEW,
    key,
    typeof source === "bigint" ? { cursor: String(source) } : { item: source },
  );
  const target = notificationTarget(value);
  const { kind, title, body, scheduled, question, approval } = value;
  if (
    target === null ||
    (typeof source === "string") !== (target.session_id === "inbox") ||
    (kind !== "reply_finished" && kind !== "answer_needed")
  ) {
    throw new ServiceError("invalid");
  }
  if (
    typeof title !== "string" ||
    typeof body !== "string" ||
    !/^[^\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]{1,96}$/u.test(
      title,
    ) ||
    !/^[^\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]{1,120}$/u.test(
      body,
    )
  ) {
    throw new ServiceError("invalid");
  }
  const asking = kind === "answer_needed";
  if (
    (scheduled !== undefined && (scheduled !== true || asking)) ||
    (question !== undefined && !asking) ||
    (approval !== undefined &&
      (approval !== true || !asking || question !== undefined)) ||
    (target.session_id === CHANNEL_APPROVALS &&
      (!asking || question !== undefined)) ||
    (target.session_id === "inbox" &&
      (!asking || question !== undefined || approval !== undefined))
  ) {
    throw new ServiceError("invalid");
  }
  return {
    ...target,
    kind,
    title,
    body,
    ...(scheduled === undefined ? {} : { scheduled }),
    ...(question === undefined
      ? {}
      : { question: notificationQuestion(question) }),
    ...(approval === undefined ? {} : { approval }),
  };
}
