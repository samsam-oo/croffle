import { create } from "@bufbuild/protobuf";
import { useMemo, useState } from "react";

import { EventSchema } from "../generated/croffle/v1/envelope_pb";
import type { ChatEvent, Engine } from "../features/connection";

/**
 * Design preview only: static, made-up bots, nodes, devices, and
 * conversations. Nothing here talks to an engine; actions only change this
 * memory.
 */

/** Obvious placeholder so key-gated UI renders enabled; never a real key. */
const PREVIEW_KEY = "design-preview-key-not-a-secret";
/** This browser's device ID; its events read as "you". */
const SELF = 1n;
/** Another paired device that typed a node command. */
const TEAMMATE = 3n;

type Draft = Pick<ChatEvent, "kind" | "sessionId"> &
  Partial<Pick<ChatEvent, "text" | "actorId" | "approvalId">>;

function append(
  events: readonly ChatEvent[],
  drafts: readonly Draft[],
): readonly ChatEvent[] {
  let cursor = events.at(-1)?.cursor ?? 0n;
  return [
    ...events,
    ...drafts.map(({ sessionId, ...fields }) => {
      cursor += 1n;
      return create(EventSchema, {
        actorId: SELF,
        ...fields,
        cursor,
        sessionId,
        botId: sessionId,
      });
    }),
  ];
}

type Line = readonly [kind: string, text?: string, actorId?: bigint];

const SCRIPT: readonly (readonly [bigint, readonly Line[]])[] = [
  [
    1n,
    [
      ["user", "Did last night's backup finish?"],
      ["ai_started"],
      ["ai_tool", "/run@2 tail -1 backup.log"],
      ["result", "02:31 backup complete (4.2 GB)"],
      ["assistant", "Yes, it finished at 02:31 with no errors."],
      ["ai_started"],
      ["assistant", "Two older snapshots are still on disk."],
      ["ai_started"],
      ["assistant", "Want me to clear them?"],
      [
        "channel",
        "slack 1766.0002\nCould someone post the backup summary here?",
      ],
      ["user", "/run@2 trash old-snapshots", TEAMMATE],
      ["approval_requested", "/run@2 trash old-snapshots", TEAMMATE],
    ],
  ],
  [
    2n,
    [
      ["user", "Draft a short release note."],
      ["ai_started"],
      ["ai_delta", "This update brings a calmer workspace: "],
      ["ai_delta", "chats read like a messenger and "],
    ],
  ],
  [
    3n,
    [
      ["user", "How much disk is left?"],
      ["ai_started"],
      ["ai_tool", "/run@2 df -h /"],
    ],
  ],
  [
    4n,
    [
      ["user", "Do the site checks pass?"],
      ["ai_started"],
      ["ai_tool", "/run@2 make check"],
      ["result", "48 checks passed"],
      ["assistant", "All 48 pass. Ready to publish."],
    ],
  ],
  [
    5n,
    [
      ["user", "Translate the guide into Spanish."],
      ["ai_started"],
      ["ai_fallback", "claude:2"],
      ["ai_failed", "limited"],
    ],
  ],
];

type Demo = Pick<Engine, "bots" | "nodes" | "devices" | "events">;

/** Juniper waits on approval 1; Maple replies; Atlas runs a tool; Wren is done; Quill failed. */
const DEMO: Demo = {
  bots: [
    { id: 1, name: "Juniper", sessionId: 1n },
    { id: 2, name: "Maple", sessionId: 2n },
    { id: 3, name: "Atlas", sessionId: 3n },
    { id: 4, name: "Wren", sessionId: 4n },
    { id: 5, name: "Quill", sessionId: 5n },
  ],
  nodes: [{ id: 2, scopes: 7, online: true }],
  devices: [
    { id: 1, kind: "device", revoked: false },
    { id: 2, kind: "node", revoked: false },
    { id: 3, kind: "device", revoked: false },
    { id: 4, kind: "device", revoked: true },
  ],
  events: SCRIPT.reduce<readonly ChatEvent[]>(
    (events, [sessionId, lines]) =>
      append(
        events,
        lines.map(([kind, text = "", actorId = SELF]) => ({
          kind,
          sessionId,
          text,
          actorId,
          approvalId: kind === "approval_requested" ? 1n : 0n,
        })),
      ),
    [],
  ),
};

/** The preview's engine: fixture data plus memory-only actions. */
export function useFixtureEngine(): Engine {
  const [state, setState] = useState(DEMO);

  return useMemo(() => {
    const add = (drafts: readonly Draft[]) => {
      setState((current) => ({
        ...current,
        events: append(current.events, drafts),
      }));
    };
    const reset = () => {
      setState(DEMO);
    };
    return {
      ...state,
      status: "online",
      error: null,
      deviceId: SELF,
      key: PREVIEW_KEY,
      pair: reset,
      disconnect: reset,
      refresh: () => {
        // Fixture data has nothing newer to load.
      },
      send: (sessionId, text) => {
        add([
          { kind: "user", sessionId, text },
          { kind: "ai_started", sessionId },
          { kind: "assistant", sessionId, text: "Noted." },
        ]);
        return true;
      },
      decide: (approvalId, approve) => {
        const sessionId = state.events.find(
          (event) => event.approvalId === approvalId,
        )?.sessionId;
        if (sessionId === undefined) return;
        add([
          {
            kind: approve ? "approval_approved" : "approval_denied",
            sessionId,
            approvalId,
          },
          ...(approve
            ? [
                {
                  kind: "result",
                  sessionId,
                  approvalId,
                  text: "Moved 2 to Trash",
                },
              ]
            : []),
        ]);
      },
      cancel: (sessionId) => {
        // A tool call cut off by the stop ends without output.
        const last = state.events.findLast(
          (event) => event.sessionId === sessionId,
        );
        add([
          ...(last?.kind === "ai_tool"
            ? [{ kind: "error", sessionId, text: "unavailable" }]
            : []),
          { kind: "ai_cancelled", sessionId },
        ]);
        return Promise.resolve(true);
      },
      grant: (nodeId, scopes) => {
        setState((current) => ({
          ...current,
          nodes: current.nodes.map((node) =>
            node.id === nodeId ? { ...node, scopes } : node,
          ),
        }));
      },
      revoke: (id) => {
        if (BigInt(id) === SELF) {
          reset();
          return;
        }
        setState((current) => ({
          ...current,
          devices: current.devices.map((device) =>
            device.id === id ? { ...device, revoked: true } : device,
          ),
        }));
      },
      createBot: (name) => {
        setState((current) => {
          const id = Math.max(0, ...current.bots.map((bot) => bot.id)) + 1;
          return {
            ...current,
            bots: [...current.bots, { id, name, sessionId: BigInt(id) }],
          };
        });
      },
    } satisfies Engine;
  }, [state]);
}
