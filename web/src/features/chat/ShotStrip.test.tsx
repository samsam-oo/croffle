import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Bot, ChatEvent, Engine } from "../connection";
import type { Shot } from "../screen/shots";
import { Conversation } from "./Conversation";

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };

const fake = vi.hoisted((): { shots: readonly Shot[] } => ({ shots: [] }));

vi.mock("../screen/shots", () => ({
  useScreenshots: (_engine: Engine, sessionId: bigint) =>
    sessionId === 10n ? fake.shots : [],
}));

afterEach(() => {
  fake.shots = [];
});

const event = (
  cursor: number,
  kind: string,
  text = "",
  approvalId = 0,
): ChatEvent =>
  create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    text,
    botId: 1n,
    sessionId: bot.sessionId,
    approvalId: BigInt(approvalId),
    actorId: 3n,
  });

const shot = (cursor: number, title = "Computer"): Shot => ({
  cursor: BigInt(cursor),
  title,
  url: `data:image/png;base64,${btoa(String(cursor))}`,
});

const engineWith = (events: ChatEvent[]): Engine => ({
  status: "online",
  error: null,
  deviceId: 3n,
  key: "",
  bots: [bot],
  nodes: [],
  defaultBrowser: false,
  devices: [],
  events,
  pair: vi.fn(),
  disconnect: vi.fn(),
  send: vi.fn(() => true),
  decide: vi.fn(),
  cancel: vi.fn(() => Promise.resolve(true)),
  grant: vi.fn(),
  revoke: vi.fn(),
  createBot: vi.fn(),
  refresh: vi.fn(),
});

/** One run of three calls, then words. */
const run = [
  event(1, "ai_started"),
  event(2, "ai_tool", '/computer@4 {"type":"screenshot"}'),
  event(3, "result", "Screen observed"),
  event(4, "ai_tool", "/read notes.txt"),
  event(5, "result", "Some notes"),
  event(6, "ai_tool", "/browser screenshot"),
  event(7, "result", "Browser action done"),
  event(8, "assistant", "The report is open."),
];

/** The same run with its times, so every call has facts to open to. */
const timed = run.map((logged) => ({
  ...logged,
  createdAtMs: logged.cursor * 1000n,
}));

const COMPUTER_STEP = "Checked the screen";
const BROWSER_STEP = "Looked at the web page";

const buttons = () =>
  screen.queryAllByRole("button", { name: /^Open .* screenshot$/u });

/** The line of the run, which opens and closes the list of its calls. */
const line = () => screen.getByTitle("3 tool calls");

/** The line of one call in the run, or of the picture in an approval. */
const step = (title: string) => screen.getByTitle(title);

/** What the line opens and closes. */
const detailsOf = (summary: HTMLElement) => {
  const details = summary.closest("details");
  if (details === null) {
    throw new Error("the line opens nothing");
  }
  return details;
};

/** Clicks the line, and lets the page hear that it opened or closed. */
const flip = async (user: UserEvent, summary: HTMLElement) => {
  const details = detailsOf(summary);
  const toggled = new Promise<void>((resolve) => {
    details.addEventListener(
      "toggle",
      () => {
        resolve();
      },
      { once: true },
    );
  });
  await user.click(summary);
  await act(() => toggled);
};

/** The pictures in `place`, seen or not, by their address. */
const pictures = (place: Element) =>
  // A bot's drawn avatar is an SVG image, no screenshot.
  Array.from(
    place.querySelectorAll("img:not([src^='data:image/svg+xml'])"),
    (image) => image.getAttribute("src"),
  );

/** The pictures of each call in the run, in order. */
const byCall = () =>
  Array.from(detailsOf(line()).querySelector("ul")?.children ?? [], pictures);

/** No picture is anywhere in the page, nor a way to one. */
const expectNoPicture = () => {
  expect(pictures(document.body)).toEqual([]);
  expect(buttons()).toEqual([]);
};

describe("screenshots in the chat", () => {
  it("are inside the exact call they came from, whatever else arrived", async () => {
    const user = userEvent.setup();
    // Out of order, and with one of a result and one not in the log.
    fake.shots = [shot(6, "Browser"), shot(2), shot(5), shot(99)];
    render(<Conversation engine={engineWith(run)} bot={bot} />);
    await flip(user, line());

    await flip(user, step("Read file notes.txt"));
    expectNoPicture();
    await flip(user, step(BROWSER_STEP));
    expect(byCall()).toEqual([[], [], [shot(6).url]]);
    await flip(user, step(COMPUTER_STEP));
    expect(byCall()).toEqual([[shot(2).url], [], [shot(6).url]]);
    expect(pictures(document.body)).toHaveLength(2);
    for (const button of buttons()) {
      expect(button).toBeVisible();
    }
  });

  it.each([
    ["nothing else to tell", run],
    ["facts of its own", timed],
  ])(
    "are in the page only while both the run and a call with %s are open",
    async (_, events) => {
      const user = userEvent.setup();
      fake.shots = [shot(2)];
      render(<Conversation engine={engineWith(events)} bot={bot} />);
      expect(detailsOf(line())).not.toHaveAttribute("open");
      expectNoPicture();

      await flip(user, line());
      expect(detailsOf(step(COMPUTER_STEP))).not.toHaveAttribute("open");
      expectNoPicture();

      await flip(user, step(COMPUTER_STEP));
      expect(pictures(document.body)).toEqual([shot(2).url]);
      await flip(user, step(COMPUTER_STEP));
      expectNoPicture();

      // Closed around an open call, the run opens again without its picture.
      await flip(user, step(COMPUTER_STEP));
      expect(pictures(document.body)).toEqual([shot(2).url]);
      await flip(user, line());
      expectNoPicture();
      await flip(user, line());
      expectNoPicture();

      await flip(user, step(COMPUTER_STEP));
      expect(pictures(document.body)).toEqual([shot(2).url]);
    },
  );

  it("are hidden again once the reader returns to a call left open", async () => {
    const user = userEvent.setup();
    const engine = engineWith(timed);
    fake.shots = [shot(2)];
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    await flip(user, line());
    await flip(user, step(COMPUTER_STEP));
    expect(pictures(document.body)).toEqual([shot(2).url]);

    rerender(<Conversation engine={engine} bot={bot} visible={false} />);
    rerender(<Conversation engine={engine} bot={bot} />);
    await waitFor(() => {
      expect(detailsOf(line())).not.toHaveAttribute("open");
      expectNoPicture();
    });
    await flip(user, line());
    expectNoPicture();
  });

  it("are behind one line of the approval that let the action run, not of another one", async () => {
    const user = userEvent.setup();
    const request = '{"type":"screenshot"}';
    const action = `/computer@4 ${request}`;
    fake.shots = [shot(5)];
    render(
      <Conversation
        engine={engineWith([
          event(1, "ai_started"),
          event(2, "approval_requested", action, 7),
          event(3, "approval_approved", "", 7),
          event(4, "result", "Screen observed", 7),
          event(5, "approval_requested", action, 8),
          event(6, "approval_approved", "", 8),
          event(7, "result", "Screen observed", 8),
          event(8, "assistant", "Done."),
        ])}
        bot={bot}
      />,
    );
    const cards = screen.getAllByRole("article");
    expect(
      cards.map((card) => card.querySelectorAll("details").length),
    ).toEqual([0, 1]);
    const card = cards[1];
    if (card === undefined) {
      throw new Error("no second approval");
    }
    const picture = within(card).getByTitle("Computer screenshot");
    /** What was approved and what came of it, whatever the picture does. */
    const expectAction = () => {
      for (const text of ["Approved", "Computer input", request]) {
        expect(within(card).getByText(text)).toBeVisible();
      }
      expect(within(card).getByText("Screen observed")).toBeVisible();
    };
    expect(picture).toBeVisible();
    expect(detailsOf(picture)).not.toHaveAttribute("open");
    expectNoPicture();
    expectAction();

    await flip(user, picture);
    expect(cards.map(pictures)).toEqual([[], [shot(5).url]]);
    expect(buttons()).toHaveLength(1);
    expectAction();

    await flip(user, picture);
    expectNoPicture();
    expectAction();
  });

  it("make a plain call one to open as they come late, and go once no longer kept", async () => {
    const user = userEvent.setup();
    fake.shots = [shot(2)];
    const { rerender } = render(
      <Conversation engine={engineWith(run.slice(0, 1))} bot={bot} />,
    );
    expectNoPicture();
    fake.shots = [];
    rerender(<Conversation engine={engineWith(run)} bot={bot} />);
    await flip(user, line());
    expect(screen.getByText(COMPUTER_STEP)).toBeVisible();
    expect(screen.queryByTitle(COMPUTER_STEP)).toBeNull();

    fake.shots = [shot(2), shot(6, "Browser")];
    rerender(<Conversation engine={engineWith(run)} bot={bot} />);
    expect(detailsOf(step(COMPUTER_STEP))).not.toHaveAttribute("open");
    expectNoPicture();
    await flip(user, step(COMPUTER_STEP));
    await flip(user, step(BROWSER_STEP));
    expect(byCall()).toEqual([[shot(2).url], [], [shot(6).url]]);

    // The oldest gives way; the other stays as the user opened it.
    fake.shots = [shot(6, "Browser")];
    rerender(<Conversation engine={engineWith(run)} bot={bot} />);
    expect(byCall()).toEqual([[], [], [shot(6).url]]);
    expect(screen.getByText(COMPUTER_STEP)).toBeVisible();
    expect(screen.queryByTitle(COMPUTER_STEP)).toBeNull();
  });

  it("join the facts of a call the user has open, and leave them open", async () => {
    const user = userEvent.setup();
    const { rerender } = render(
      <Conversation engine={engineWith(timed)} bot={bot} />,
    );
    await flip(user, line());
    await flip(user, step(COMPUTER_STEP));
    const facts = () => within(detailsOf(step(COMPUTER_STEP)));
    expect(facts().getByText("took 1.0 s")).toBeVisible();
    expectNoPicture();

    fake.shots = [shot(2)];
    rerender(<Conversation engine={engineWith(timed)} bot={bot} />);
    expect(facts().getByText("took 1.0 s")).toBeVisible();
    expect(
      facts().getByRole("button", { name: "Open Computer screenshot" }),
    ).toBeVisible();

    fake.shots = [];
    rerender(<Conversation engine={engineWith(timed)} bot={bot} />);
    expect(facts().getByText("took 1.0 s")).toBeVisible();
    expectNoPicture();
  });

  it("go, also one open larger, once the chat is out of sight", async () => {
    const user = userEvent.setup();
    const engine = engineWith(run);
    fake.shots = [shot(2)];
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    await flip(user, line());
    await flip(user, step(COMPUTER_STEP));
    await user.click(
      screen.getByRole("button", { name: "Open Computer screenshot" }),
    );
    expect(screen.getByRole("dialog")).toBeVisible();
    rerender(<Conversation engine={engine} bot={bot} visible={false} />);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(pictures(document.body)).toEqual([]);
  });

  it.each([
    ["a call", run, [line, () => step(BROWSER_STEP)]],
    [
      "an approval",
      [
        event(1, "ai_started"),
        event(6, "approval_requested", "/browser screenshot", 7),
        event(7, "approval_approved", "", 7),
        event(8, "result", "Browser action done", 7),
      ],
      [() => step("Browser screenshot")],
    ],
  ])(
    "open larger from %s, and closing one goes back to it",
    async (_, events, lines) => {
      const user = userEvent.setup();
      fake.shots = [shot(6, "Browser")];
      render(<Conversation engine={engineWith(events)} bot={bot} />);
      for (const summary of lines) {
        await flip(user, summary());
      }
      const button = screen.getByRole("button", {
        name: "Open Browser screenshot",
      });
      await user.click(button);
      expect(
        within(
          screen.getByRole("dialog", { name: "Browser screenshot" }),
        ).getByRole("img", { name: "Browser screenshot" }),
      ).toHaveAttribute("src", shot(6).url);
      await user.keyboard("{Escape}");
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(button).toHaveFocus();

      await user.click(button);
      await user.click(screen.getByRole("img", { name: "Browser screenshot" }));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(button).toHaveFocus();
    },
  );
});
