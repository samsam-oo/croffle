import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { haptic } from "../../ios";
import type { ChatModels, ChatPick } from "../ai/ChatAiModel";
import type { Bot, Engine } from "../connection";
import { RequestError } from "../connection/http";
import { attachmentsOf } from "./attachments";
import { NEW_SESSION, useNewChat } from "./useNewChat";

vi.mock(import("../../ios"), async (importOriginal) => ({
  ...(await importOriginal()),
  haptic: vi.fn(),
}));

const scout: Bot = { id: 1, name: "Scout", sessionId: 11n };
const ada: Bot = { id: 2, name: "Ada", sessionId: 12n };

const engine: Engine = {
  status: "online",
  error: null,
  deviceId: 3n,
  key: "",
  bots: [scout, ada],
  nodes: [],
  defaultBrowser: false,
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
  describe("with images", () => {
    const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

    /** The new chat with one image attached and no text. */
    async function setup(overrides: Partial<Engine>) {
      const drafts = new Map<bigint, string>([[NEW_SESSION, ""]]);
      const attachments = attachmentsOf(drafts);
      await attachments.add(NEW_SESSION, [
        new File([new Uint8Array(PNG)], "cat.png"),
      ]);
      const onCreated = vi.fn();
      const { result } = renderHook(() =>
        useNewChat({
          engine: { ...engine, ...overrides },
          drafts,
          models: { get: () => undefined, set: () => undefined },
          onCreated,
        }),
      );
      const send = async () => {
        act(() => {
          result.current.send([1], "", undefined);
        });
        await waitFor(() => {
          expect(result.current.sending).toBe(false);
        });
      };
      return { drafts, attachments, onCreated, result, send };
    }

    it("doesn't attach a late image to a new draft after its bot was deleted", async () => {
      const attachments = attachmentsOf(new Map());
      const pending = attachments.add(NEW_SESSION, [
        new File([new Uint8Array(PNG)], "private.png"),
      ]);
      attachments.clear(NEW_SESSION);
      await pending;
      expect(attachments.get(NEW_SESSION)).toMatchObject({
        images: [],
        reading: 0,
      });
    });

    it("creates no chat for an image that cannot be uploaded, and keeps it", async () => {
      const changeTree = vi.fn(() => Promise.resolve(40));
      const send = vi.fn(() => true);
      const uploadImage = vi
        .fn<(image: Blob) => Promise<string>>()
        .mockRejectedValueOnce(new RequestError(400, "invalid"))
        .mockResolvedValueOnce("a".repeat(32));
      const chat = await setup({ changeTree, send, uploadImage });

      await chat.send();
      expect(changeTree).not.toHaveBeenCalled();
      expect(chat.result.current.problem).toMatch(/refused an image/u);
      expect(chat.attachments.get(NEW_SESSION).images).toHaveLength(1);

      await chat.send();
      expect(changeTree).toHaveBeenCalledOnce();
      expect(send).toHaveBeenCalledExactlyOnceWith(40n, "", undefined, [
        "a".repeat(32),
      ]);
      expect(chat.onCreated).toHaveBeenCalledExactlyOnceWith(40, true);
      expect(chat.attachments.get(NEW_SESSION).images).toEqual([]);
      expect(chat.drafts.size).toBe(0);
    });

    it("leaves the images in the created chat when its message is refused", async () => {
      const chat = await setup({
        send: () => false,
        uploadImage: () => Promise.resolve("a".repeat(32)),
      });

      await chat.send();
      expect(chat.onCreated).toHaveBeenCalledExactlyOnceWith(40, false);
      expect(chat.attachments.get(NEW_SESSION).images).toEqual([]);
      expect(chat.attachments.get(40n).images).toHaveLength(1);
      expect([...chat.drafts]).toEqual([[40n, ""]]);
    });
  });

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

  it.each([
    { name: "taps once when the first message is sent", taps: 1 },
    {
      name: "stays still when the chat is created but its message is refused",
      send: () => false,
      taps: 0,
    },
    {
      name: "stays still when the chat cannot be created",
      changeTree: () => Promise.reject(new Error("offline")),
      taps: 0,
    },
  ])(
    "$name",
    async ({
      send = () => true,
      changeTree = () => Promise.resolve(40),
      taps,
    }) => {
      vi.mocked(haptic).mockClear();
      const { result } = renderHook(() =>
        useNewChat({
          engine: { ...engine, send, changeTree },
          drafts: new Map(),
          models: { get: () => undefined, set: () => undefined },
          onCreated: () => undefined,
        }),
      );

      await act(async () => {
        result.current.send([1], "hello", undefined);
        // A second press while the chat is being created sends nothing.
        result.current.send([1], "hello", undefined);
        await Promise.resolve();
      });

      expect(vi.mocked(haptic).mock.calls).toEqual(
        Array.from({ length: taps }, () => ["impact"]),
      );
    },
  );
});
