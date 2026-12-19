/**
 * Telemetry and optional OLLO routes of the engine's JSON API. Same request
 * rules as the connection feature: path-only URLs, the device key only in
 * the `Authorization` header, small bounded bodies, exact field checks.
 */

/** Largest response body read; these replies are a few booleans. */
const MAX_BODY_CHARS = 4096;

export interface TelemetryState {
  enabled: boolean;
  asked: boolean;
  /** Whether the engine has a report endpoint at all. */
  configured: boolean;
}

export interface HostedState {
  configured: boolean;
  loggedIn: boolean;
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
  body?: Record<string, string | boolean>,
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

function hosted(value: Record<string, unknown>): HostedState {
  return {
    configured: flag(value["configured"]),
    loggedIn: flag(value["logged_in"]),
  };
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

export async function getHosted(key: string): Promise<HostedState> {
  return hosted(await request("GET", "/api/hosted", key));
}

export async function login(key: string, code: string): Promise<HostedState> {
  return hosted(await request("POST", "/api/hosted/login", key, { code }));
}

export async function logout(key: string): Promise<HostedState> {
  return hosted(await request("POST", "/api/hosted/logout", key, {}));
}
