import { vi } from "vitest";

import type { ChatEvent, Engine } from "../features/connection";

/** An engine that is online with `events` and nothing else. */
export function engineWith(events: readonly ChatEvent[] = []): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 1n,
    key: "",
    bots: [],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events,
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
  };
}
