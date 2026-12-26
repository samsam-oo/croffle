/**
 * Signing in to an MCP server from the app window, in the apps that can
 * receive the provider's answer themselves and mark the page before any
 * script runs (native/). The app starts the sign-in on the engine, opens the
 * provider's page in the system's browser, and hands the answer that comes
 * back to this device on to the engine. No address, code, or key passes
 * through this page. Everywhere else, browsers and older apps included,
 * there is no such sign-in.
 */

import { invoke } from "@tauri-apps/api/core";

import { RequestError } from "../connection/http";

/**
 * What the app refuses with, and the status the engine sends with that code.
 * `open_failed` comes after the engine started the sign-in.
 */
const STATUS: Readonly<Record<string, number>> = {
  invalid: 400,
  unauthorized: 401,
  forbidden: 403,
  not_found: 404,
  conflict: 409,
  limited: 429,
  unavailable: 503,
  open_failed: 200,
};

/** Whether the app around this page can sign in to MCP servers. */
export function nativeMcp(): boolean {
  return document.documentElement.dataset["croffleMcp"] === "true";
}

/**
 * Starts signing in to a server, or approves the AI's request to, and opens
 * the provider's page in the system's browser; only for a click. How it ends
 * is in the engine's sign-in status. A refusal is a `RequestError` with the
 * engine's code, or `open_failed` when the sign-in started but the browser
 * did not open; its status is 0 when the app gave no known answer.
 */
export async function startNativeMcp(request: {
  readonly id: string;
  /** The approval to give; its request then says everything but the ID. */
  readonly approval_id?: string;
  readonly client_id?: string;
  readonly scope?: string;
}): Promise<void> {
  try {
    await invoke("mcp_sign_in", { request });
  } catch (error) {
    const code = typeof error === "string" ? error : "";
    const status = STATUS[code];
    throw status === undefined
      ? new RequestError(0, "unknown")
      : new RequestError(status, code);
  }
}

/**
 * Stops waiting for the provider's answer on this device, if the app does.
 * Never fails: the app stops by itself when the sign-in's time is over.
 */
export async function cancelNativeMcp(id: string): Promise<void> {
  if (!nativeMcp()) return;
  try {
    await invoke("cancel_mcp_sign_in", { id });
  } catch {
    // The engine no longer takes the answer of a sign-in it ended.
  }
}
