import { create } from "@bufbuild/protobuf";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatRoom, Engine } from "../connection";
import { navigate } from "../shell/navigation";
import { QuickChat } from "./QuickChat";
import { useQuickChatOpen } from "./useQuickChatOpen";

function room(id = 40): ChatRoom {
  return {
    id,
    botId: 1,
    members: [],
    title: "Weekend plans",
    folderId: null,
    pinned: false,
    archived: false,
    activity: 2,
  };
}

function engineWith(patch: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "fake-quick-session-key",
    bots: [
      { id: 1, name: "Scout", sessionId: 11n },
      { id: 2, name: "Ada", sessionId: 12n },
    ],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events: [],
    tree: { folders: [], chats: [] },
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
    ...patch,
  };
}

const native = vi.fn<Parameters<typeof mockIPC>[0]>();

beforeEach(() => {
  native.mockReset().mockReturnValue(null);
  mockIPC(native);
  document.documentElement.dataset["croffleQuickChat"] = "macos";
});

afterEach(() => {
  clearMocks();
  delete document.documentElement.dataset["croffleQuickChat"];
});

function field() {
  return screen.getByRole("textbox", { name: "Message" });
}

async function send(text: string) {
  const user = userEvent.setup();
  await user.type(field(), text);
  await user.click(screen.getByRole("button", { name: "Send message" }));
}

function handoff(chatId: number | null, botIds: readonly number[] = []) {
  fireEvent(
    window,
    new CustomEvent("croffle-open-quick-chat", { detail: { chatId, botIds } }),
  );
}

describe("quick conversation", () => {
  it("creates once, shows the returned chat, sends follow-ups there and opens that exact chat", async () => {
    const engine = engineWith();
    const view = render(<QuickChat engine={engine} />);
    await send("Plan a walk");
    await waitFor(() => {
      expect(engine.send).toHaveBeenCalledWith(40n, "Plan a walk");
    });
    expect(engine.changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      bot_id: 1,
      members: [],
      title: "New chat",
      folder_id: null,
    });
    const updated = {
      ...engine,
      // A roster refresh must not redirect this session to a different bot.
      bots: [...engine.bots].reverse(),
      tree: { folders: [], chats: [room()] },
      events: [
        create(EventSchema, {
          cursor: 1n,
          sessionId: 40n,
          botId: 1n,
          actorId: 3n,
          kind: "user",
          text: "Plan a walk",
        }),
        create(EventSchema, {
          cursor: 2n,
          sessionId: 40n,
          botId: 1n,
          kind: "assistant",
          text: "Take the river path.",
        }),
      ],
    };
    view.rerender(<QuickChat engine={updated} />);
    expect(await screen.findByText("Take the river path.")).toBeInTheDocument();
    expect(screen.getByText("Weekend plans")).toBeInTheDocument();
    await send("How far is it?");
    expect(engine.send).toHaveBeenLastCalledWith(40n, "How far is it?");
    expect(engine.changeTree).toHaveBeenCalledTimes(1);
    await userEvent.click(screen.getByRole("button", { name: "Open in app" }));
    expect(native).toHaveBeenCalledWith("quick_chat_window", {
      action: "open",
      chatId: 40,
    });
    expect(window.location.pathname).toBe("/");
  });

  it("keeps an unsent draft through the picker and hands off only recipient IDs", async () => {
    const engine = engineWith();
    render(<QuickChat engine={engine} />);
    const user = userEvent.setup();
    await user.type(field(), "Private unsent words");
    await user.click(screen.getByRole("button", { name: "Choose bots" }));
    await user.click(screen.getByRole("checkbox", { name: "Scout" }));
    await user.click(screen.getByRole("checkbox", { name: "Ada" }));
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(field()).toHaveValue("Private unsent words");
    await user.click(screen.getByRole("button", { name: "Open in app" }));
    expect(native).toHaveBeenCalledWith("quick_chat_window", {
      action: "open",
      botIds: [2],
      keepDraft: true,
    });
    expect(engine.changeTree).not.toHaveBeenCalled();
    expect(engine.send).not.toHaveBeenCalled();
    expect(engine.pair).not.toHaveBeenCalled();
    expect(JSON.stringify(native.mock.calls)).not.toContain(
      "Private unsent words",
    );
  });

  it("starts a different session when the recipients of a sent chat are changed", async () => {
    const changeTree = vi.fn(() => Promise.resolve(40));
    const engine = engineWith({ changeTree });
    render(<QuickChat engine={engine} />);
    await send("First chat");
    await waitFor(() => {
      expect(engine.send).toHaveBeenCalledWith(40n, "First chat");
    });
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Choose bots" }));
    await user.click(screen.getByRole("checkbox", { name: "Scout" }));
    await user.click(screen.getByRole("checkbox", { name: "Ada" }));
    await user.click(screen.getByRole("button", { name: "Close" }));
    changeTree.mockResolvedValueOnce(41);
    await send("Second chat");
    await waitFor(() => {
      expect(engine.send).toHaveBeenLastCalledWith(41n, "Second chat");
    });
    expect(engine.changeTree).toHaveBeenLastCalledWith({
      op: "chat",
      bot_id: 2,
      members: [],
      title: "New chat",
      folder_id: null,
    });
  });

  it("retains a refused first send and retries in the created session, not another new chat", async () => {
    const engine = engineWith({ send: vi.fn(() => false) });
    render(<QuickChat engine={engine} />);
    await send("Keep this question");
    await waitFor(() => {
      expect(engine.send).toHaveBeenCalledWith(40n, "Keep this question");
    });
    expect(field()).toHaveValue("Keep this question");
    vi.mocked(engine.send).mockReturnValue(true);
    await userEvent.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenLastCalledWith(40n, "Keep this question");
    expect(engine.changeTree).toHaveBeenCalledTimes(1);
    expect(field()).toHaveValue("");
  });

  it("reports an open failure and keeps the draft available for another try", async () => {
    const engine = engineWith();
    native.mockImplementation((_, args) =>
      typeof args === "object" && "action" in args && args["action"] === "open"
        ? Promise.reject(new Error("unavailable"))
        : null,
    );
    render(<QuickChat engine={engine} />);
    await userEvent.type(field(), "Still here");
    await userEvent.click(screen.getByRole("button", { name: "Open in app" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Try Open in app again",
    );
    expect(field()).toHaveValue("Still here");
    expect(screen.getByRole("button", { name: "Open in app" })).toBeEnabled();
  });
});

describe("main-window handoff", () => {
  it("keeps a handoff received while the main window is still loading its stored key", () => {
    const engine = engineWith();
    const loading: Engine = { ...engine, key: "", status: "connecting" };
    const view = renderHook(
      ({ connection }) => {
        useQuickChatOpen(connection);
      },
      {
        initialProps: { connection: loading },
      },
    );
    act(() => {
      handoff(40);
    });
    expect(engine.refresh).not.toHaveBeenCalled();
    view.rerender({ connection: engine });
    expect(engine.refresh).toHaveBeenCalledOnce();
    expect(window.location.pathname).toBe("/");
    view.rerender({
      connection: { ...engine, tree: { folders: [], chats: [room()] } },
    });
    expect(window.location.pathname).toBe("/chats/40");
  });

  it("refreshes a stale tree and waits for the exact chat before closing settings", () => {
    const engine = engineWith();
    navigate("workspace", "11");
    navigate("settings", "general");
    const view = renderHook(
      ({ connection }) => {
        useQuickChatOpen(connection);
      },
      {
        initialProps: { connection: engine },
      },
    );
    act(() => {
      handoff(40);
    });
    expect(engine.refresh).toHaveBeenCalledOnce();
    expect(window.location.pathname).toBe("/settings/general");
    view.rerender({
      connection: { ...engine, tree: { folders: [], chats: [room()] } },
    });
    expect(window.location.pathname).toBe("/chats/40");
    expect(window.location.search).toBe("");
    expect(engine.pair).not.toHaveBeenCalled();
    expect(engine.disconnect).not.toHaveBeenCalled();
  });

  it("opens a recipient draft without putting any message or credential in the route", () => {
    renderHook(() => {
      useQuickChatOpen(engineWith());
    });
    act(() => {
      handoff(null, [2, 1]);
    });
    expect(window.location.pathname + window.location.search).toBe(
      "/chats/new?bots=2,1",
    );
  });

  it("never applies a pending old-account handoff to a replacement pairing", () => {
    const engine = engineWith();
    const view = renderHook(
      ({ connection }) => {
        useQuickChatOpen(connection);
      },
      {
        initialProps: { connection: engine },
      },
    );
    act(() => {
      handoff(40);
    });
    view.rerender({
      connection: {
        ...engine,
        key: "different-fake-pairing",
        tree: { folders: [], chats: [room()] },
      },
    });
    expect(window.location.pathname).toBe("/");
  });
});
