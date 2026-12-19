import type { Event } from "../../generated/croffle/v1/envelope_pb";

export type { Event as ChatEvent } from "../../generated/croffle/v1/envelope_pb";

/** A bot of the shared roster with its session. */
export interface Bot {
  id: number;
  name: string;
  sessionId: bigint;
}

/** A paired node; `scopes` is the granted bit set, 0 while pending. */
export interface NodeInfo {
  id: number;
  scopes: number;
  online: boolean;
}

/** A paired device or node as listed by the engine, without secrets. */
export interface Device {
  id: number;
  kind: string;
  revoked: boolean;
}

export type EngineStatus =
  "unpaired" | "pairing" | "connecting" | "online" | "offline";

/** Everything the app reads from and does with the engine. */
export interface Engine {
  status: EngineStatus;
  error: string | null;
  deviceId: bigint;
  key: string;
  bots: readonly Bot[];
  nodes: readonly NodeInfo[];
  devices: readonly Device[];
  events: readonly Event[];
  pair: (input: string) => void;
  disconnect: () => void;
  send: (sessionId: bigint, text: string) => boolean;
  decide: (approvalId: bigint, approve: boolean) => void;
  /**
   * Asks the engine to stop the AI turn that `ai_started` event `turn`
   * opened; resolves to false when the request failed.
   */
  cancel: (sessionId: bigint, turn: bigint) => Promise<boolean>;
  grant: (nodeId: number, scopes: number) => void;
  revoke: (id: number) => void;
  createBot: (name: string) => void;
  refresh: () => void;
}
