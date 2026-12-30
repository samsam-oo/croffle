import { useState } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { NEW_SESSION, useNewChat } from "../chat/useNewChat";
import type { Bot, Engine } from "../connection";
import { QuickComposer } from "./QuickComposer";

const scout: Bot = { id: 1, name: "Scout", sessionId: 11n };
const ada: Bot = { id: 2, name: "Ada", sessionId: 12n };

function engineWith(overrides: Partial<Engine> = {}): Engine {
  return {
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
    ...overrides,
  };
}

function Conversation({
  engine,
  drafts,
}: {
  readonly engine: Engine;
  readonly drafts: Map<bigint, string>;
}) {
  const [sessionId, setSession] = useState(NEW_SESSION);
  const draft = useNewChat({
    engine,
    drafts,
    models: { get: () => undefined, set: () => undefined },
    onCreated: (id) => {
      setSession(BigInt(id));
    },
  });
  return (
    <QuickComposer
      engine={engine}
      bot={{ ...scout, sessionId }}
      to={[1]}
      drafts={drafts}
      draft={draft}
    />
  );
}

function setup(overrides: Partial<Engine> = {}) {
  const engine = engineWith(overrides);
  const drafts = new Map<bigint, string>();
  render(<Conversation engine={engine} drafts={drafts} />);
  return {
    engine,
    drafts,
    user: userEvent.setup(),
    field: () =>
      screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Message" }),
  };
}

describe("quick message field", () => {
  it("keeps a refused new draft, retries once, then sends follow-ups in the created chat", async () => {
    const changeTree = vi
      .fn<NonNullable<Engine["changeTree"]>>()
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValue(40);
    const { engine, drafts, field, user } = setup({ changeTree });
    await user.type(field(), "Keep this question");
    await user.keyboard("{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("Not sent");
    expect(field()).toHaveValue("Keep this question");
    expect(drafts.get(NEW_SESSION)).toBe("Keep this question");
    expect(engine.send).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Send message" }));
    await waitFor(() => {
      expect(engine.send).toHaveBeenCalledExactlyOnceWith(
        40n,
        "Keep this question",
      );
    });
    expect(field()).toHaveValue("");
    expect(changeTree).toHaveBeenCalledTimes(2);
    await user.type(field(), "And the next step?{Enter}");
    expect(changeTree).toHaveBeenCalledTimes(2);
    expect(engine.send).toHaveBeenLastCalledWith(40n, "And the next step?");
    expect(drafts.has(NEW_SESSION)).toBe(false);
  });

  it("retries a refused first message in its existing chat, never creating another", async () => {
    const send = vi
      .fn<Engine["send"]>()
      .mockReturnValueOnce(false)
      .mockReturnValue(true);
    const { engine, drafts, field, user } = setup({ send });
    await user.type(field(), "Do not lose this{Enter}");
    await screen.findByText("Not sent. Check the connection and try again.");
    expect(field()).toHaveValue("Do not lose this");
    expect(drafts.get(40n)).toBe("Do not lose this");
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(field()).toHaveValue("");
    expect(engine.changeTree).toHaveBeenCalledOnce();
    expect(send.mock.calls).toEqual([
      [40n, "Do not lose this"],
      [40n, "Do not lose this"],
    ]);
  });

  it("only confirms an IME composition on Enter and keeps the text-only controls", async () => {
    const { engine, field, user } = setup({
      uploadImage: vi.fn(),
      uploadFile: vi.fn(),
    });
    expect(field()).toHaveFocus();
    expect(
      screen.queryByRole("button", { name: /Attach|Mention/u }),
    ).not.toBeInTheDocument();
    fireEvent.compositionStart(field());
    fireEvent.change(field(), { target: { value: "こんにちは" } });
    fireEvent.keyDown(field(), {
      key: "Enter",
      isComposing: true,
      keyCode: 229,
    });
    fireEvent.compositionEnd(field(), { data: "こんにちは" });
    fireEvent.keyUp(field(), { key: "Enter" });
    expect(engine.changeTree).not.toHaveBeenCalled();
    expect(field()).toHaveValue("こんにちは");
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(engine.send).toHaveBeenCalledExactlyOnceWith(40n, "こんにちは");
    });
    expect(field()).toHaveValue("");
  });
});
