/**
 * The updates of the preview's nodes: `studio-mac.local` runs an older
 * version and is updated with its button. `?nodes=busy` has a bot use it,
 * `failed` starts after an update that failed, `manual` has it started by
 * hand, and `pending` adds a computer that waits for approval. Nothing is
 * downloaded.
 */
import type { NodeInfo } from "../features/connection";

export const START = new URLSearchParams(window.location.search).get("nodes");

const NOW = "1.0.5";
const LATEST = "1.0.6";
/** The node that is connected, see `fixtures.ts`. */
const ONLINE = 2;
/** How long each step of an update takes here, in milliseconds. */
const STEP_MS = 2500;

export const PENDING_NODE: NodeInfo = {
  id: 11,
  scopes: 0,
  effective: 0,
  supported: 31,
  bot_ids: null,
  online: true,
  hostname: "office-linux",
};

/** When the update was asked for, if it was. */
let startedAt: number | null = null;

function stateNow(): string {
  if (startedAt === null) return START === "failed" ? "failed" : "idle";
  const step = Math.floor((Date.now() - startedAt) / STEP_MS);
  return ["downloading", "verifying", "restarting"][step] ?? "done";
}

/** Answers the update of a node, as the engine does. */
export function nodeUpdate(method: string, path: string): unknown {
  const id = Number(/^\/api\/nodes\/(\d+)\/update$/u.exec(path)?.[1]);
  const online = id === ONLINE;
  if (method === "POST" && online) startedAt = Date.now();
  const state = online ? stateNow() : "idle";
  const manual = START === "manual";
  const done = state === "done";
  return {
    version: !online ? "" : done ? LATEST : NOW,
    platform: online ? "macos-aarch64" : "",
    daemon: online && !manual,
    can_update: online && !manual,
    busy: online && START === "busy" && !done,
    state,
    target: state === "idle" ? "" : LATEST,
    error: state === "failed" ? "the new process did not connect" : "",
    online,
    supported: online,
    latest_version: online ? LATEST : "",
    available: online && !manual && (state === "idle" || state === "failed"),
    release_error: "",
    manual_command: "cargo install --path node --locked --force --bin croffle",
    verification: "github_https_sha256_no_signature",
  };
}
