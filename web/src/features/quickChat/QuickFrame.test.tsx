import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Bot, Engine } from "../connection";
import { MAX_MEMBERS } from "../connection/tree";
import { QuickFrame } from "./QuickFrame";

vi.mock(import("@tauri-apps/api/core"), async (importOriginal) => ({
  ...(await importOriginal()),
  invoke: vi.fn(),
}));

const bots: readonly Bot[] = [
  { id: 1, name: "Scout", sessionId: 11n },
  { id: 2, name: "Ada", sessionId: 12n },
  { id: 3, name: "Ann", sessionId: 13n },
];

function engineWith(choices = bots): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots: choices,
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
  };
}

function Picker({
  engine = engineWith(),
  initial = [1],
}: {
  readonly engine?: Engine;
  readonly initial?: readonly number[];
}) {
  const [to, choose] = useState(initial);
  return (
    <QuickFrame
      engine={engine}
      to={to}
      title="Planning"
      chatId={null}
      busy={false}
      onChoose={choose}
      history={null}
      onOpen={vi.fn()}
    >
      <p>Write here</p>
    </QuickFrame>
  );
}

beforeEach(() => {
  vi.mocked(invoke).mockReset().mockResolvedValue(undefined);
});

afterEach(() => {
  delete document.documentElement.dataset["croffleQuickChat"];
});

describe("quick window", () => {
  it("searches all bots, keeps explicit choices and returns from the picker with Escape", async () => {
    render(<Picker />);
    const user = userEvent.setup();
    const caption = screen.getByRole("button", { name: "Choose bots" });
    await user.click(caption);
    const search = screen.getByRole("searchbox", { name: "Search bots" });
    expect(search).toHaveFocus();
    await user.type(search, "Ada");
    expect(
      screen.queryByRole("checkbox", { name: "Scout" }),
    ).not.toBeInTheDocument();
    await user.keyboard("{Enter}");
    expect(search).toHaveValue("");
    expect(screen.getByRole("checkbox", { name: "Ada" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    await user.click(screen.getByRole("button", { name: "Selected" }));
    expect(
      screen.queryByRole("checkbox", { name: "Ann" }),
    ).not.toBeInTheDocument();
    await user.type(search, "Ann");
    expect(screen.getByRole("checkbox", { name: "Ann" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(search).toHaveValue("");
    expect(caption).toHaveAttribute("aria-expanded", "true");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("searchbox")).not.toBeInTheDocument();
    expect(caption).toHaveTextContent("Scout, Ada");
    expect(caption).toHaveFocus();
  });

  it("does not close the picker when Escape belongs to an input method", async () => {
    render(<Picker />);
    await userEvent.click(screen.getByRole("button", { name: "Choose bots" }));
    const search = screen.getByRole("searchbox", { name: "Search bots" });
    fireEvent.compositionStart(search);
    fireEvent.keyDown(search, { key: "Escape" });
    expect(screen.getByRole("searchbox")).toBeInTheDocument();
    fireEvent.compositionEnd(search, { data: "あ" });
    fireEvent.keyDown(search, { key: "Escape" });
    expect(screen.getByRole("searchbox")).toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalledWith("quick_chat_window", {
      action: "close",
    });
  });

  it("does not let Enter bypass the bot selection limit", async () => {
    const choices = Array.from(
      { length: MAX_MEMBERS + 1 },
      (_, index): Bot => ({
        id: index + 1,
        name: `Bot ${String(index + 1)}`,
        sessionId: BigInt(index + 1),
      }),
    );
    render(
      <Picker
        engine={engineWith(choices)}
        initial={choices.slice(0, MAX_MEMBERS).map(({ id }) => id)}
      />,
    );
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Choose bots" }));
    const name = `Bot ${String(MAX_MEMBERS + 1)}`;
    await user.type(screen.getByRole("searchbox"), name);
    expect(screen.getByRole("checkbox", { name })).toBeDisabled();
    await user.keyboard("{Enter}");
    expect(screen.getByRole("checkbox", { name })).toHaveAttribute(
      "aria-checked",
      "false",
    );
  });

  it("offers real Windows actions and opens the same conversation", async () => {
    document.documentElement.dataset["croffleQuickChat"] = "windows";
    const open = vi.fn();
    const props = {
      engine: engineWith(),
      to: [1],
      title: "Planning",
      chatId: 40,
      busy: false,
      onChoose: vi.fn(),
      onOpen: open,
    };
    const { rerender } = render(
      <QuickFrame {...props} history={null}>
        <p>Write here</p>
      </QuickFrame>,
    );
    const user = userEvent.setup();
    for (const [name, action] of [
      ["Minimize window", "minimize"],
      ["Maximize or restore window", "maximize"],
      ["Close window", "close"],
    ] as const) {
      await user.click(screen.getByRole("button", { name }));
      expect(invoke).toHaveBeenCalledWith("quick_chat_window", { action });
    }
    await user.click(screen.getByRole("button", { name: "Open in app" }));
    expect(open).toHaveBeenCalledOnce();
    rerender(
      <QuickFrame {...props} history={<div role="log">An answer</div>}>
        <p>Write here</p>
      </QuickFrame>,
    );
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith("quick_chat_window", {
        action: "chat",
      });
    });
    expect(screen.getByRole("log")).toHaveTextContent("An answer");
    expect(screen.getByText("Write here")).toBeInTheDocument();
  });

  it("reports a refused native window operation without drawing macOS window buttons", async () => {
    vi.mocked(invoke).mockRejectedValueOnce(new Error("refused"));
    render(<Picker />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t change the window",
    );
    expect(
      screen.queryByRole("button", { name: /Minimize|Maximize|Close window/u }),
    ).not.toBeInTheDocument();
  });
});
