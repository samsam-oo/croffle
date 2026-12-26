/**
 * Telemetry and notification routes of the engine's JSON API. Same request
 * rules as the connection feature: path-only URLs, the device key only in
 * the `Authorization` header, small bounded bodies, exact field checks.
 */

import {
  CHANNEL_APPROVALS,
  isBinding,
  isRequestId,
  notificationTarget,
  type NotificationAlert,
  type NotificationQuestion,
} from "../../liveNotifications";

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
}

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

function fields(raw: string): Record<string, unknown> {
  const value: unknown = JSON.parse(raw);
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new ServiceError("invalid");
  }
  return value as Record<string, unknown>;
}

function flag(value: unknown): boolean {
  if (typeof value !== "boolean") {
    throw new ServiceError("invalid");
  }
  return value;
}

async function request(
  method: "GET" | "POST",
  path: string,
  key: string,
  body?: Record<string, string | boolean | null>,
): Promise<Record<string, unknown>> {
  const headers = new Headers({
    Accept: "application/json",
    Authorization: `Bearer ${key}`,
  });
  if (body !== undefined) {
    headers.set("Content-Type", "application/json");
  }
  const response = await fetch(path, {
    method,
    headers,
    body: body === undefined ? null : JSON.stringify(body),
    cache: "no-store",
    credentials: "same-origin",
    redirect: "error",
    referrerPolicy: "no-referrer",
  });
  const raw = await response.text();
  if (raw.length > MAX_BODY_CHARS) {
    throw new ServiceError("invalid");
  }
  if (!response.ok) {
    let code = "unavailable";
    try {
      const error = fields(raw)["error"];
      if (typeof error === "string" && /^[a-z][a-z0-9_]{0,63}$/.test(error)) {
        code = error;
      }
    } catch {
      // Not an engine error body, for example an older engine's 404 page.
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
  return { gateway, enabled: flag(value["enabled"]) };
}

export async function getTelemetry(key: string): Promise<TelemetryState> {
  return telemetry(await request("GET", "/api/telemetry", key));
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
      "POST",
      "/api/telemetry",
      key,
      first ? { enabled, first } : { enabled },
    ),
  );
}

/** Sends one fixed report kind and nothing else; the reply is not needed. */
export async function report(key: string, kind: ReportKind): Promise<void> {
  await request("POST", "/api/telemetry/report", key, { kind });
}

export async function getNotifications(
  key: string,
): Promise<NotificationsState> {
  return notifications(await request("GET", "/api/notifications", key));
}

/**
 * Hands the engine the token it sends this device's notifications with, or
 * with null makes it forget the one it has.
 */
export async function setNotifications(
  key: string,
  sendToken: string | null,
  previewKey: string | null = null,
): Promise<NotificationsState> {
  return notifications(
    await request("POST", "/api/notifications", key, {
      send_token: sendToken,
      ...(sendToken !== null && previewKey !== null
        ? { preview_key: previewKey }
        : {}),
    }),
  );
}

export async function notificationBinding(key: string): Promise<string> {
  const { binding } = await request("GET", "/api/notifications/binding", key);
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
  cursor: bigint,
): Promise<NotificationAlert> {
  const value = await request("POST", "/api/notifications/preview", key, {
    cursor: String(cursor),
  });
  const target = notificationTarget(value);
  const { kind, title, body, scheduled, question, approval } = value;
  if (
    target === null ||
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
    (target.session_id === CHANNEL_APPROVALS && approval === undefined)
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
