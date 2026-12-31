import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { RequestError } from "../connection/http";
import {
  archivedChats,
  type ArchiveCursor,
  type ArchivedChat,
  type ArchiveQuery,
} from "./archive";

const KEY = "fake-device-key-for-tests-only";
const AT = 1_800_000_000_000;
const NEXT: ArchiveCursor = {
  id: 12,
  number: 48,
  title: "여름 여행",
  sort: "activity_desc",
  through: 100,
  max_id: 20,
  unknown: false,
};

function stored(change: Partial<ArchivedChat> = {}): ArchivedChat {
  return {
    id: 12,
    bot_id: 2,
    members: [],
    bots: [{ id: 2, name: "Maple" }],
    title: "여름 여행",
    folder_id: 4,
    folder_path: [{ id: 4, title: "지난 기록", archived: true }],
    archived: false,
    archived_by_folder: true,
    archived_at_ms: null,
    created_at_ms: AT - 1_000,
    activity: 48,
    message_count: 2,
    first_message_at_ms: AT - 500,
    last_message_at_ms: AT,
    last_activity_at_ms: AT,
    message_match: null,
    ...change,
  };
}

let response: unknown;
let status: number;
const fetcher = vi.fn<typeof fetch>();

beforeEach(() => {
  response = { chats: [stored()], next: null };
  status = 200;
  fetcher.mockReset();
  fetcher.mockImplementation(() =>
    Promise.resolve(Response.json(response, { status })),
  );
  vi.stubGlobal("fetch", fetcher);
});

afterEach(() => vi.unstubAllGlobals());

function sent(): Record<string, unknown> {
  const call = fetcher.mock.calls[0];
  const body = call?.[1]?.body;
  if (typeof body !== "string") throw new Error("Missing request body");
  return JSON.parse(body) as Record<string, unknown>;
}

describe("archived chat client", () => {
  it("uses the existing same-origin authenticated client without enabling message search", async () => {
    expect(await archivedChats(KEY)).toEqual({ chats: [stored()], next: null });
    const call = fetcher.mock.calls[0];
    expect(call?.[0]).toBe("/api/chat/archived");
    expect(call?.[1]?.method).toBe("POST");
    expect(new Headers(call?.[1]?.headers).get("Authorization")).toBe(
      `Bearer ${KEY}`,
    );
    expect(sent()).toEqual({});
  });

  it("passes every supported filter without confusing root with all folders", async () => {
    const query: ArchiveQuery = {
      q: "  여름 여행  ",
      search_messages: false,
      bot_id: 2,
      folder_id: null,
      kind: "group",
      created_from_ms: AT - 5_000,
      created_to_ms: AT,
      archived_from_ms: AT - 4_000,
      archived_to_ms: AT,
      archived_by_folder: true,
      sort: "archived_asc",
      limit: 20,
    };
    await archivedChats(KEY, query);
    expect(sent()).toEqual({ ...query, q: "여름 여행" });
  });

  it("preserves the continuation object, including unknown-date ordering", async () => {
    const next = {
      ...NEXT,
      title: `첫줄\n둘째줄\t${"🧇".repeat(110)}`,
      sort: "archived_asc" as const,
      unknown: true,
    };
    response = { chats: [stored()], next };
    const page = await archivedChats(KEY, { sort: "archived_asc", limit: 1 });
    expect(page.next).toEqual(next);
    if (page.next === null) throw new Error("Missing continuation");
    await archivedChats(KEY, {
      sort: "archived_asc",
      limit: 1,
      after: page.next,
    });
    const second = fetcher.mock.calls[1]?.[1]?.body;
    expect(typeof second === "string" ? JSON.parse(second) : null).toEqual({
      sort: "archived_asc",
      limit: 1,
      after: next,
    });
  });

  it("never exposes unsolicited message content, even if its shape is invalid", async () => {
    response = {
      chats: [
        {
          ...stored(),
          message_match: { snippet: "private unsolicited text" },
          last_message: { text: "unrelated latest message" },
        },
      ],
      next: null,
    };
    const result = await archivedChats(KEY, { q: "여행" });
    expect(result.chats[0]).toEqual(stored());
    expect(result.chats[0]).not.toHaveProperty("last_message");
  });

  it("does not expose contents merely because text scope is enabled without a query", async () => {
    response = {
      chats: [{ ...stored(), message_match: "unsolicited" }],
      next: null,
    };
    expect(
      (await archivedChats(KEY, { search_messages: true })).chats[0]
        ?.message_match,
    ).toBeNull();
  });

  it("returns only the server's matching snippet after explicit text-search opt-in", async () => {
    const message_match = {
      cursor: 44,
      bot_id: 2,
      role: "assistant" as const,
      created_at_ms: AT,
      snippet: "…여행 예산을 정리했어요.",
    };
    response = { chats: [stored({ message_match })], next: null };
    const result = await archivedChats(KEY, {
      q: "여행",
      search_messages: true,
    });
    expect(result.chats[0]?.message_match).toEqual(message_match);
    expect(sent()).toEqual({ q: "여행", search_messages: true });
  });

  it("accepts a user-authored match without a bot author", async () => {
    const message_match = {
      cursor: 44,
      bot_id: 0,
      role: "user" as const,
      created_at_ms: AT,
      snippet: "여행 계획을 세워 줘.",
    };
    response = { chats: [stored({ message_match })], next: null };
    expect(
      (await archivedChats(KEY, { q: "여행", search_messages: true })).chats[0]
        ?.message_match,
    ).toEqual(message_match);
  });

  it("takes a chat with friends, which has no bot", async () => {
    const message_match = {
      cursor: 1,
      bot_id: 0,
      role: "post",
      author: "a".repeat(32),
      author_bot: 0,
      created_at_ms: AT,
      snippet: "여행 준비",
    };
    for (const bot_id of [0, null, undefined]) {
      response = {
        chats: [{ ...stored(), bot_id, bots: [], message_match }],
        next: null,
      };
      const { chats } = await archivedChats(KEY, {
        q: "여행",
        search_messages: true,
      });
      expect(chats[0]).toMatchObject({
        bot_id: 0,
        message_match: { role: "post", snippet: "여행 준비" },
      });
    }
  });

  it("keeps an empty archive empty without manufacturing product data", async () => {
    response = { chats: [], next: null };
    expect(await archivedChats(KEY)).toEqual({ chats: [], next: null });
  });

  it.each([
    { q: "" },
    { q: "a" },
    { q: "a".repeat(257) },
    { q: "one two three four five six seven eight nine" },
    { q: "two\nlines" },
    { q: "two\twords" },
    { q: "two\u007fwords" },
    { bot_id: 0 },
    { bot_id: 1.5 },
    { folder_id: -1 },
    { limit: 0 },
    { limit: 101 },
    { limit: Number.NaN },
    { created_from_ms: -1 },
    { created_to_ms: 8_640_000_000_000_001 },
    { archived_from_ms: AT, archived_to_ms: AT - 1 },
    { created_from_ms: AT, created_to_ms: AT - 1 },
    { archived_from_ms: AT, archived_to_ms: AT },
    { created_from_ms: AT, created_to_ms: AT },
    { kind: "shared" },
    { sort: "invalid" },
    { search_messages: "true" },
    { archived_by_folder: 1 },
    { after: { ...NEXT, sort: "created_asc" } },
    { after: { ...NEXT, number: Number.POSITIVE_INFINITY } },
    { after: { ...NEXT, title: "여행".repeat(3_000) } },
  ])(
    "refuses invalid or oversized queries before sending: %j",
    async (query) => {
      await expect(
        archivedChats(KEY, query as ArchiveQuery),
      ).rejects.toMatchObject({ code: "invalid" });
      expect(fetcher).not.toHaveBeenCalled();
    },
  );

  it.each([
    { id: 0 },
    { bot_id: "2" },
    { message_count: -1 },
    { activity: Number.MAX_SAFE_INTEGER + 1 },
    { created_at_ms: -1 },
    { last_message_at_ms: "yesterday" },
    { first_message_at_ms: undefined },
    { archived: false, archived_by_folder: false },
    { archived_by_folder: "true" },
    { folder_id: 0 },
    { members: [0] },
    { bots: [{ id: 2, name: null }] },
    { folder_path: [{ id: 4, title: "Old", archived: 1 }] },
  ])("refuses malformed server metadata: %j", async (change) => {
    response = { chats: [{ ...stored(), ...change }], next: null };
    await expect(archivedChats(KEY)).rejects.toMatchObject({ code: "invalid" });
  });

  it.each([
    {
      cursor: 0,
      bot_id: 2,
      role: "assistant",
      created_at_ms: AT,
      snippet: "旅",
    },
    { cursor: 1, bot_id: 2, role: "tool", created_at_ms: AT, snippet: "旅" },
    { cursor: 1, bot_id: 2, role: "user", created_at_ms: null, snippet: "旅" },
    { cursor: 1, bot_id: 2, role: "user", created_at_ms: AT, snippet: 4 },
  ])("strictly validates opted-in matches: %j", async (message_match) => {
    response = { chats: [{ ...stored(), message_match }], next: null };
    await expect(
      archivedChats(KEY, { q: "여행", search_messages: true }),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it("rejects duplicate chats rather than making restoration ambiguous", async () => {
    response = { chats: [stored(), stored()], next: null };
    await expect(archivedChats(KEY)).rejects.toMatchObject({ code: "invalid" });
  });

  it("rejects a page larger than requested", async () => {
    response = { chats: [stored(), stored({ id: 13 })], next: null };
    await expect(archivedChats(KEY, { limit: 1 })).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it.each([
    { ...NEXT, unknown: "false" },
    { ...NEXT, through: -1 },
    { ...NEXT, max_id: 0 },
    { ...NEXT, sort: "title_asc" },
    "not-a-cursor",
  ])("refuses invalid continuations: %j", async (next) => {
    response = { chats: [stored()], next };
    await expect(archivedChats(KEY)).rejects.toMatchObject({ code: "invalid" });
  });

  it("rejects an empty page that claims there is another page", async () => {
    response = { chats: [], next: NEXT };
    await expect(archivedChats(KEY)).rejects.toMatchObject({ code: "invalid" });
  });

  it("propagates server authorization errors without falling back to the tree", async () => {
    status = 403;
    response = { error: "forbidden" };
    await expect(archivedChats(KEY)).rejects.toEqual(
      new RequestError(403, "forbidden"),
    );
  });

  it("propagates an unreachable engine", async () => {
    const offline = new TypeError("offline");
    fetcher.mockRejectedValueOnce(offline);
    await expect(archivedChats(KEY)).rejects.toBe(offline);
  });
});
