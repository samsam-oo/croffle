import { create } from "@bufbuild/protobuf";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Bot, ChatEvent, Engine } from "../connection";
import { StepShots } from "../screen/shots";
import { plainCanvas } from "../../test/canvas";
import { Conversation } from "./Conversation";

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };

const event = (cursor: number, kind: string, text = ""): ChatEvent =>
  create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    text,
    botId: 1n,
    sessionId: bot.sessionId,
  });

const engine: Engine = {
  status: "online",
  error: null,
  deviceId: 3n,
  key: "",
  bots: [bot],
  nodes: [],
  devices: [],
  events: [
    event(1, "ai_started"),
    event(2, "ai_tool", '/computer@4 {"type":"screenshot"}'),
    event(3, "ai_screen", "1:4"),
    event(4, "result", "Screen observed"),
    event(5, "assistant", "The report is open."),
  ],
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

/** The chat with one screenshot per cursor, the one of 5 as its turn ended. */
function renderShots(...cursors: readonly number[]) {
  const picture = plainCanvas();
  const shots = new StepShots();
  shots.start(0n);
  for (const cursor of cursors) {
    picture.shade += 40;
    shots.settle(
      {
        cursor: BigInt(cursor),
        turn: cursor > 5 ? 6n : 1n,
        botId: 1n,
        target: { nodeId: 4, botId: null },
        last: cursor === 5,
      },
      "Studio",
      document.createElement("canvas"),
    );
  }
  render(<Conversation engine={engine} bot={bot} shots={shots} />);
  return shots;
}

const strips = () =>
  screen.queryAllByRole("list", { name: "Step screenshots" });

describe("step screenshots in the chat", () => {
  it("follow the call they show the end of, and the last one the reply", () => {
    // The turn of the one at 8 is not in the log.
    renderShots(4, 5, 8);
    expect(strips()).toHaveLength(2);
    const rows = strips()[0]?.closest("ol")?.children ?? [];
    expect(
      Array.from(rows, (row) => row.getAttribute("data-slot") === "step-shots"),
    ).toEqual([false, true, false, true]);
    expect(rows[2]).toHaveTextContent("The report is open.");
  });

  it("open larger", async () => {
    const user = userEvent.setup();
    renderShots(4);
    await user.click(
      screen.getByRole("button", { name: /^Open screenshot of Studio, / }),
    );
    const picture = within(
      screen.getByRole("dialog", { name: "Step screenshot" }),
    ).getByRole("img", { name: "Screen of Studio after a step" });
    // The app's policy refuses `blob:` pictures.
    expect(picture.getAttribute("src")).toMatch(/^data:image\/jpeg;/);
  });

  it("go away at once from the one Turn off, which leaves the focus in the log", async () => {
    const user = userEvent.setup();
    const shots = renderShots(4, 5);
    await user.click(screen.getByRole("button", { name: "Turn off" }));
    expect(strips()).toEqual([]);
    expect(shots.get()).toMatchObject({ on: false, shots: [] });
    expect(screen.getByRole("log")).toHaveFocus();
  });
});
