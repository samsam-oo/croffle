import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ChatModels, ChatPick } from "../ai/ChatAiModel";
import type { Bot, Engine } from "../connection";
import { NEW_SESSION, useNewChat } from "./useNewChat";

const scout: Bot = { id: 1, name: "Scout", sessionId: 11n };
const ada: Bot = { id: 2, name: "Ada", sessionId: 12n };

const engine: Engine = {
  status: "online",
  error: null,
  deviceId: 3n,
  key: "",
  bots: [scout, ada],
  nodes: [],
  devices: [],
  events: [],
  pair: vi.fn(),
  disconnect: vi.fn(),
  send: vi.fn(() => true),
  decide: vi.fn(),
  cancel: vi.fn(() => Promise.resolve(true)),
  grant: vi.fn(),
  revoke: vi.fn(),
  createBot: vi.fn(),
  refresh: vi.fn(),
  changeTree: vi.fn(() => Promise.resolve(40)),
};

const pick: ChatPick = {
  provider: "codex",
  accountId: 5,
  baseAccountId: 5,
  savedModel: "",
  model: "gpt-5",
};

describe("useNewChat", () => {
  it("moves the recipient's model pick to the created chat and forgets the rest", async () => {
    const held = new Map<string, ChatPick>([
      [`${String(NEW_SESSION)}:1`, pick],
      [`${String(NEW_SESSION)}:2`, pick],
    ]);
    const keyOf = (bot: Bot) => `${String(bot.sessionId)}:${String(bot.id)}`;
    const models: ChatModels = {
      get: (bot) => held.get(keyOf(bot)),
      set: (bot, next) => {
        if (next === null) held.delete(keyOf(bot));
        else held.set(keyOf(bot), next);
      },
    };
    const override = {
      provider: "codex",
      model: "gpt-5",
      accountId: 5,
    } as const;
    const onCreated = vi.fn();
    const { result } = renderHook(() =>
      useNewChat({ engine, drafts: new Map(), models, onCreated }),
    );

    await act(async () => {
      result.current.send([2], "hello", override);
      await Promise.resolve();
    });

    expect(engine.send).toHaveBeenCalledExactlyOnceWith(40n, "hello", override);
    expect(onCreated).toHaveBeenCalledExactlyOnceWith(40, true);
    expect([...held]).toEqual([["40:2", pick]]);
  });
});
