import { renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { applyLocal, useLocalAction } from "./manageLocal";

/** What the app was told to do, one list for every action used here. */
function listen() {
  const run = vi.fn();
  const hook = renderHook(() => {
    useLocalAction("open_chat", run);
    useLocalAction("open_browser", run);
    useLocalAction("new_chat", run);
    useLocalAction("chat_model", run);
    useLocalAction("open_settings", run);
    useLocalAction("pane_width", run);
    useLocalAction("search_chats", run);
    useLocalAction("screen_view", run);
    useLocalAction("draft", run);
  });
  return { run, hook };
}

describe("an approved action for this device", () => {
  it.each([
    { op: "open_chat", chat_id: 21 },
    { op: "open_chat", chat_id: 21, cursor: 900 },
    { op: "open_browser", chat_id: 21 },
    { op: "new_chat" },
    { op: "new_chat", bot_ids: [2, 1] },
    { op: "chat_model" },
    { op: "chat_model", chat_id: 21, model: "", account_id: 3, fast: false },
    { op: "open_settings" },
    { op: "open_settings", page: "bot-settings", id: 7, view: "approvals" },
    { op: "pane_width", width: null },
    { op: "search_chats", query: "" },
    { op: "screen_view", width: null },
    { op: "screen_view", size: "large", corner: "top-left", pinned: false },
    { op: "draft", text: "😀".repeat(4000) },
  ])("reaches the part of the app that owns it: %j", async (body) => {
    const { run } = listen();
    await applyLocal(body);
    expect(run).toHaveBeenCalledExactlyOnceWith(body);
  });

  it.each([
    null,
    "open_chat",
    [],
    {},
    { op: "toString" },
    { op: "eval", code: "1" },
    { op: "open_chat" },
    { op: "open_chat", chat_id: "21" },
    { op: "open_chat", chat_id: 0 },
    { op: "open_chat", chat_id: 2 ** 53 },
    { op: "open_chat", chat_id: 21, url: "https://example.com/" },
    { op: "new_chat", bot_ids: [] },
    { op: "new_chat", bot_ids: [1, 1] },
    { op: "new_chat", bot_ids: Array.from({ length: 65 }, (_, at) => at + 1) },
    { op: "chat_model", account_id: 3 },
    { op: "open_settings", page: "../chats" },
    { op: "open_settings", page: "https://example.com" },
    { op: "open_settings", page: "nodes/3" },
    { op: "open_settings", id: 3 },
    { op: "open_settings", page: "nodes", view: "scopes" },
    { op: "pane_width" },
    { op: "pane_width", width: 1.5 },
    { op: "search_chats", query: "a".repeat(201) },
    { op: "screen_view" },
    { op: "screen_view", corner: "center" },
    { op: "screen_view", width: 0 },
    { op: "draft", chat_id: 21 },
    { op: "draft", text: " \n" },
    { op: "draft", text: "a".repeat(4001) },
    { op: "draft", text: "hello", send: true },
  ])("is refused unless it is spelled out exactly: %j", async (body) => {
    const { run } = listen();
    await expect(applyLocal(body)).rejects.toThrow("does not know this action");
    expect(run).not.toHaveBeenCalled();
  });

  it("fails while nothing on the page can carry it out", async () => {
    const { run, hook } = listen();
    hook.unmount();
    await expect(applyLocal({ op: "open_chat", chat_id: 21 })).rejects.toThrow(
      "Nothing open on this page",
    );
    expect(run).not.toHaveBeenCalled();
  });
});
