import { create } from "@bufbuild/protobuf";
import {
  act,
  createEvent,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import {
  RpcDataSchema,
  RpcFilesSchema,
} from "../../generated/croffle/v1/rpc_pb";
import type { RpcFrame } from "../../generated/croffle/v1/rpc_pb";
import type { RpcClient, RpcRequest } from "../connection/rpc";
import { RpcError } from "../connection/rpc";
import type { Bot, ChatEvent, Engine, PendingSend } from "../connection";
import type { AskRequest } from "./asking/types";
import { Conversation } from "./Conversation";
import { NewChat } from "./NewChat";

const { rpcCall } = vi.hoisted(() => ({
  rpcCall: vi.fn<RpcClient["call"]>(),
}));

vi.mock(import("../connection/rpc"), async (importOriginal) => {
  const original = await importOriginal();
  return {
    ...original,
    rpcFor: vi.fn((key: string) =>
      Object.assign(new original.RpcClient(key), { call: rpcCall }),
    ),
  };
});

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };

function engineWith(overrides: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots: [bot],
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
    uploadImage: vi.fn(),
    uploadFile: vi.fn(),
    ...overrides,
  };
}

const sent = (cursor: bigint, fileCount: number, text = ""): ChatEvent =>
  create(EventSchema, {
    cursor,
    kind: "user",
    botId: 1n,
    sessionId: 10n,
    actorId: 3n,
    text,
    fileCount,
  });

const log = () => screen.getByRole("log", { name: "Conversation with Scout" });

describe("dropping files on a chat", () => {
  const dataTransfer = (name = "notes.txt") => ({
    files: [new File(["a"], name)],
    types: ["Files"],
    dropEffect: "none",
  });
  const overlay = () => screen.queryByText("Drop to attach");

  it("takes them anywhere on the pane and says so while they are held", async () => {
    render(<Conversation engine={engineWith()} bot={bot} />);
    fireEvent.dragOver(log(), { dataTransfer: dataTransfer() });
    expect(overlay()).toBeInTheDocument();
    fireEvent.drop(log(), { dataTransfer: dataTransfer() });
    expect(overlay()).toBeNull();
    expect(
      await screen.findByRole("button", { name: "Remove notes.txt" }),
    ).toBeEnabled();
  });

  it("takes them on a new chat's page too, away from its message field", async () => {
    render(
      <NewChat
        engine={engineWith()}
        draft={{
          to: [1],
          sending: false,
          message: null,
          problem: null,
          send: vi.fn(),
          choose: vi.fn(),
        }}
        to={[1]}
        lead={bot}
        drafts={new Map()}
        ai={{ state: null, reload: vi.fn(), applyBot: vi.fn() }}
        models={{ get: vi.fn(), set: vi.fn() }}
        visible
        people={null}
        navigation={null}
        autoFocus={false}
        wide
        onChoose={vi.fn()}
      />,
    );
    const heading = screen.getByRole("heading", { name: "New chat" });
    fireEvent.dragOver(heading, { dataTransfer: dataTransfer() });
    expect(overlay()).toBeInTheDocument();
    fireEvent.drop(heading, { dataTransfer: dataTransfer() });
    expect(
      await screen.findByRole("button", { name: "Remove notes.txt" }),
    ).toBeEnabled();
  });

  it("leaves text, other places, and an open dialog alone", () => {
    render(<Conversation engine={engineWith()} bot={bot} />);
    const text = { files: [], types: ["text/plain"] };
    expect(fireEvent.dragOver(log(), { dataTransfer: text })).toBe(true);
    expect(overlay()).toBeNull();

    const refused = (target: Element) => {
      const transfer = dataTransfer();
      const over = createEvent.dragOver(target, { dataTransfer: transfer });
      fireEvent(target, over);
      // The window keeps the browser from opening it, and takes nothing.
      expect(over.defaultPrevented).toBe(true);
      expect(transfer.dropEffect).toBe("none");
      fireEvent.drop(target, { dataTransfer: dataTransfer() });
      expect(overlay()).toBeNull();
      expect(screen.queryByText("notes.txt")).toBeNull();
    };
    refused(document.body);
    const dialog = document.createElement("div");
    dialog.setAttribute("aria-modal", "true");
    document.body.append(dialog);
    refused(log());
    dialog.remove();
  });

  it("gives a question's file field its own, not the message too", async () => {
    const request: AskRequest = {
      request_id: "7",
      session_id: "10",
      bot_id: "1",
      asked_at: 0,
      prompt: {
        title: "Log",
        presentation: "form",
        questions: [{ id: "log", type: "file", title: "Which log?" }],
      },
    } as unknown as AskRequest;
    render(
      <Conversation
        engine={engineWith()}
        bot={bot}
        asking={{
          requests: [request],
          missed: new Set(),
          cards: [],
          settled: true,
          reload: vi.fn(),
          submit: vi.fn(),
        }}
      />,
    );
    const target = screen.getByRole("button", { name: "Choose file" });
    fireEvent.dragOver(target, { dataTransfer: dataTransfer() });
    expect(overlay()).toBeNull();
    fireEvent.drop(target, { dataTransfer: dataTransfer() });
    // In the question alone, whose field also has a way to remove it.
    await screen.findByText("Text the bot gets");
    expect(screen.getAllByRole("button", { name: /^Remove/u })).toHaveLength(1);
    expect(screen.queryByRole("list", { name: /to send$/u })).toBeNull();
  });
});

describe("files of a message", () => {
  const answer = create(RpcFilesSchema, {
    files: [
      { name: "보고서.pdf", kind: "pdf", size: 3_565_158, truncated: true },
      { name: "a.csv", kind: "csv", size: 12, truncated: false },
    ],
  });
  const original = "original".repeat(13_000);
  const bytes = new TextEncoder().encode(original);
  // Offline, a chat with a key asks for nothing but its files.
  const offline = (overrides: Partial<Engine>) =>
    engineWith({ status: "offline", ...overrides });
  const fetched: RpcRequest[] = [];
  let fail = false;

  beforeEach(() => {
    fetched.length = 0;
    fail = false;
    rpcCall.mockReset().mockImplementation((request) => {
      fetched.push(request);
      if (fail) return Promise.reject(new RpcError("unavailable"));
      if (request.case === "listFiles") {
        return Promise.resolve({ case: "files", value: answer });
      }
      if (request.case !== "download") throw new Error("unexpected RPC");
      const { offset } = request.value;
      return Promise.resolve({
        case: "data",
        value: create(RpcDataSchema, {
          offset,
          size: bytes.length,
          data: bytes.slice(offset, offset + 48 * 1024),
        }),
      });
    });
  });

  it("shows them once read, keeps them, and saves the original", async () => {
    const user = userEvent.setup();
    const saved: { name: string; blob: Blob }[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      const blob = made.mock.lastCall?.[0];
      if (blob !== undefined) saved.push({ name: this.download, blob });
    });
    const made = vi.fn<(blob: Blob) => string>(() => "blob:x");
    vi.stubGlobal(
      "URL",
      Object.assign(URL, { createObjectURL: made, revokeObjectURL: vi.fn() }),
    );
    const engine = offline({ key: "ab", events: [sent(901n, 2)] });
    const { unmount } = render(<Conversation engine={engine} bot={bot} />);
    const group = within(log()).getByRole("group", { name: "2 files" });
    expect(within(group).getAllByRole("button")).toHaveLength(2);
    const chip = await within(group).findByRole("button", {
      name: "Download 보고서.pdf 3.4 MB",
    });
    expect(group).toHaveTextContent(
      "Only the first part of the text of 보고서.pdf goes to the AI.",
    );
    await user.click(chip);
    await waitFor(() => {
      expect(saved).toHaveLength(1);
    });
    expect(saved[0]?.name).toBe("보고서.pdf");
    expect(await saved[0]?.blob.text()).toBe(original);
    expect(saved[0]?.blob.type).toBe("application/octet-stream");
    expect(fetched).toMatchObject([
      { case: "listFiles", value: { cursor: 901n } },
      { case: "download", value: { cursor: 901n, index: 0, offset: 0 } },
      {
        case: "download",
        value: { cursor: 901n, index: 0, offset: 48 * 1024 },
      },
      {
        case: "download",
        value: { cursor: 901n, index: 0, offset: 96 * 1024 },
      },
    ]);

    // Coming back to the chat asks for nothing again.
    unmount();
    render(<Conversation engine={engine} bot={bot} />);
    expect(screen.getByText("보고서.pdf")).toBeInTheDocument();
    expect(fetched).toHaveLength(4);
  });

  it("offers to read them again after a failure", async () => {
    fail = true;
    const user = userEvent.setup();
    render(
      <Conversation
        engine={offline({ key: "ab", events: [sent(902n, 2)] })}
        bot={bot}
      />,
    );
    const [retry] = await screen.findAllByRole("button", { name: /Retry$/u });
    fail = false;
    await user.click(retry ?? document.body);
    expect(await screen.findByText("a.csv")).toBeInTheDocument();
  });

  it("tells the user of the app that it cannot save files", async () => {
    vi.stubGlobal("isTauri", true);
    const user = userEvent.setup();
    render(
      <Conversation
        engine={offline({ key: "ab", events: [sent(903n, 2)] })}
        bot={bot}
      />,
    );
    await user.click(
      await screen.findByRole("button", { name: /^Download a\.csv/u }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Open Croffle in a browser to download it.",
    );
    expect(fetched).toMatchObject([
      { case: "listFiles", value: { cursor: 903n } },
    ]);
  });

  it("reports a failed download instead of saving a partial file", async () => {
    const user = userEvent.setup();
    const save = vi.spyOn(HTMLAnchorElement.prototype, "click");
    render(
      <Conversation
        engine={offline({ key: "ab", events: [sent(907n, 2)] })}
        bot={bot}
      />,
    );
    const file = await screen.findByRole("button", {
      name: /^Download a\.csv/u,
    });
    fail = true;
    await user.click(file);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not download the file. Check the connection and try again.",
    );
    expect(save).not.toHaveBeenCalled();
  });

  it("cancels an in-flight download when its message leaves the page", async () => {
    const user = userEvent.setup();
    const save = vi.spyOn(HTMLAnchorElement.prototype, "click");
    const { unmount } = render(
      <Conversation
        engine={offline({ key: "ab", events: [sent(908n, 2)] })}
        bot={bot}
      />,
    );
    const file = await screen.findByRole("button", {
      name: /^Download a\.csv/u,
    });
    let answer: (reply: RpcFrame["payload"]) => void = () => undefined;
    const pending = new Promise<RpcFrame["payload"]>((resolve) => {
      answer = resolve;
    });
    rpcCall.mockReturnValueOnce(pending);
    await user.click(file);
    const signal = rpcCall.mock.lastCall?.[1]?.signal;
    expect(signal?.aborted).toBe(false);
    unmount();
    expect(signal?.aborted).toBe(true);
    await act(async () => {
      answer({
        case: "data",
        value: create(RpcDataSchema, {
          offset: 0,
          size: 1,
          data: Uint8Array.of(1),
        }),
      });
      await pending;
    });
    expect(save).not.toHaveBeenCalled();
  });

  it("shows its own files at once and asks for none once confirmed", () => {
    const pending: PendingSend = {
      id: 2n ** 62n + 1n,
      sessionId: 10n,
      text: "",
      images: [],
      imageCount: 0,
      files: [{ name: "main.rs", type: "text", data: new Blob(["fn"]) }],
      sentAtMs: Date.now(),
      state: "sending",
      problem: null,
    };
    const engine = offline({ key: "ab", pending: [pending] });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    const chip = () => within(log()).getByRole("button", { name: /main\.rs/u });
    const shown = chip();
    expect(shown).toHaveAccessibleName("Download main.rs 2 bytes");
    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [sent(904n, 1)],
          pending: [],
          confirmed: new Map([["904", String(pending.id)]]),
        }}
        bot={bot}
      />,
    );
    expect(chip()).toBe(shown);
    expect(fetched).toEqual([]);
  });

  it("offers to save a file and to copy its name, and only the words beside files", async () => {
    const user = userEvent.setup();
    render(
      <Conversation
        engine={offline({
          key: "ab",
          events: [sent(905n, 2), sent(906n, 2, "Compare these")],
        })}
        bot={bot}
      />,
    );
    const write = vi.spyOn(navigator.clipboard, "writeText");
    const items = () =>
      screen.getAllByRole("menuitem").map(({ textContent }) => textContent);
    const [alone, beside] = await screen.findAllByRole("button", {
      name: /a\.csv/u,
    });
    fireEvent.contextMenu(alone ?? document.body);
    expect(items()).toEqual(["Save", "Copy name"]);
    await user.click(screen.getByRole("menuitem", { name: "Copy name" }));
    expect(write).toHaveBeenLastCalledWith("a.csv");
    fireEvent.contextMenu(beside ?? document.body);
    expect(screen.queryByRole("menu")).toBeNull();
    fireEvent.contextMenu(screen.getByText("Compare these"));
    await user.click(screen.getByRole("menuitem", { name: "Copy message" }));
    expect(write).toHaveBeenLastCalledWith("Compare these");
  });
});
