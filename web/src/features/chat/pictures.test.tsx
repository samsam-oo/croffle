import { create } from "@bufbuild/protobuf";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { AiView } from "../ai/ChatAi";
import type { Bot, ChatEvent, Engine } from "../connection";
import { settleArchive } from "./archive";
import { Conversation } from "./Conversation";
import { actionWords } from "./ApprovalCard";
import { manageSummary } from "./manageSummary";
import { activityOf, buildTimeline } from "./timeline";

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };

const AI: AiView = {
  state: {
    accounts: [
      {
        id: 1,
        provider: "codex",
        label: "Work",
        status: "signed_in",
        lastCheck: null,
        accountLabel: null,
      },
    ],
    bots: [],
  },
  reload: () => Promise.resolve(),
  applyBot: () => undefined,
};

/** An event by its kind and text, and the cursor of the step it answers. */
type Logged = readonly [kind: string, text?: string, callId?: number];

/** `log` from the cursor `first` on. */
function events(log: readonly Logged[], first = 1): ChatEvent[] {
  return log.map(([kind, text = "", callId = 0], index) =>
    create(EventSchema, {
      cursor: BigInt(first + index),
      kind,
      text,
      botId: 1n,
      sessionId: bot.sessionId,
      actorId: 3n,
      callId: BigInt(callId),
      imageCount: kind === "assistant_images" ? 1 : 0,
    }),
  );
}

function engineWith(log: ChatEvent[]): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots: [bot],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events: log,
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

function show(log: ChatEvent[]) {
  const page = (now: ChatEvent[]) => (
    <Conversation engine={engineWith(now)} bot={bot} ai={AI} />
  );
  const { rerender } = render(page(log));
  return (now: ChatEvent[]) => {
    rerender(page(now));
  };
}

const START: readonly Logged[] = [
  ["user", "Draw a cat"],
  ["ai_started"],
  ["ai_tool", "/images generate"],
];
const making = () =>
  within(screen.getByRole("log")).queryByText("Making a picture…");
const gallery = () => screen.queryByRole("group", { name: "1 image" });

describe("a picture a bot makes", () => {
  it("shows that it is being made from the log alone, until the gallery stands there", () => {
    const update = show(events(START));
    expect(making()).toBeVisible();
    expect(making()?.closest("details")).toBeNull();

    // The bot may go on talking, and the step ends right before its gallery.
    const talking: readonly Logged[] = [...START, ["ai_delta", "One moment."]];
    update(events(talking));
    expect(making()).toBeVisible();
    const made: readonly Logged[] = [
      ...talking,
      ["result", '{"account":1}', 3],
    ];
    update(events(made));
    expect(making()).toBeVisible();
    update(events([...made, ["assistant_images", "A cat"]]));
    expect(making()).toBeNull();
    expect(gallery()).toBeVisible();
  });

  it("shows it when the start of the turn is no longer loaded", () => {
    const cut = events(START).slice(2);
    show([...cut, ...events([["ai_delta", "One moment."]], 4)]);
    expect(making()).toBeVisible();
  });

  it("leaves it out where older messages end before its outcome", () => {
    const older = buildTimeline(events(START), bot.sessionId);
    const made: readonly Logged[] = [
      ...START,
      ["result", '{"account":1}', 3],
      ["assistant_images"],
      ["assistant", "Here."],
    ];
    const live = buildTimeline(events(made), bot.sessionId);
    for (const latest of [live, []]) {
      expect(
        settleArchive(older, latest).items.filter(
          ({ type }) => type === "picture",
        ),
      ).toEqual([]);
    }
  });

  it.each([
    ["ai_cancelled", "", "Picture stopped"],
    ["ai_failed", "unavailable", "Picture not finished"],
    ["assistant", "Sorry.", "Picture not finished"],
  ])("ends with the turn on %s", (kind, text, note) => {
    const log = events([...START, [kind, text]]);
    show(log);
    expect(making()).toBeNull();
    expect(screen.getByText(note)).toBeVisible();
    expect(activityOf(buildTimeline(log, bot.sessionId))).toBe("idle");
  });

  it("names the account that made it and those it passed", async () => {
    const user = userEvent.setup();
    show(
      events([
        ...START,
        [
          "result",
          '{"account":1,"reduced":true,"passed":[{"account":7,"why":"limited"}]}',
          3,
        ],
        ["assistant_images"],
        ["assistant", "Here."],
      ]),
    );
    await user.click(screen.getByText("tool call", { exact: false }));
    await user.click(screen.getByText("Made a picture"));
    const step = screen.getByText("Made a picture").closest("details");
    expect(step).toHaveTextContent("AccountCodex account Work");
    expect(step).toHaveTextContent(
      "SkippedCodex account 7 (image limit reached)",
    );
    expect(step).toHaveTextContent("Made smaller to fit the chat");
    expect(document.body).not.toHaveTextContent(/[{}]|"why"/u);
  });

  it.each([
    ["off", "Image generation is off for this bot."],
    ["no_account", "There is no Codex account. Add one in AI Accounts."],
    ["none_chosen", "No chosen account is left."],
    ["signed_out", "The account is signed out."],
    ["limited", "The image allowance is used up for now."],
    ["unsupported", "The account cannot make pictures"],
    ["refused", "OpenAI declined this picture."],
    ["timed_out", "It took too long."],
    ["too_large", "The picture is too large for the chat."],
    ["unfinished", "It ended before the picture was done."],
    ["failed", "Something went wrong."],
    ["constructor", "Something went wrong."],
  ])("tells in the chat that it failed for %s", (why, reason) => {
    show(
      events([
        ...START,
        ["error", JSON.stringify({ why }), 3],
        ["assistant", "Sorry."],
      ]),
    );
    const said = screen.getByText("Couldn't make a picture");
    expect(said).toBeVisible();
    expect(said.parentElement).toHaveTextContent(reason);
    expect(document.body).not.toHaveTextContent(/[{}]|"why"/u);
  });

  it("names the accounts it tried, in order", () => {
    show(
      events([
        ...START,
        [
          "error",
          '{"why":"refused","account":1,"passed":[{"account":3,"why":"signed_out"}]}',
          3,
        ],
      ]),
    );
    expect(
      screen.getByText(
        "Tried: Codex account 3 (signed out), Codex account Work (declined)",
      ),
    ).toBeVisible();
  });

  it.each([
    ["conflict", "The reply ended, or something changed first."],
    ["limited", "Over a limit, or too large."],
    ['{"why":', "Something went wrong."],
    ['["limited"]', "Something went wrong."],
    ['{"why":3,"account":"1","passed":[null,{}]}', "Something went wrong."],
  ])("reads the failure %s without showing it", (text, reason) => {
    show(events([...START, ["error", text, 3]]));
    expect(
      screen.getByText("Couldn't make a picture").parentElement,
    ).toHaveTextContent(reason);
    expect(document.body).not.toHaveTextContent(/[{}[\]]|"why"/u);
  });
});

describe("pictures from files", () => {
  it.each([
    ["format", "The file is not a PNG or JPEG picture."],
    ["too_large", "The picture is too large for the chat."],
    ["broken", "The picture file is damaged."],
    ["no_file", "There is no such file."],
    ["node_offline", "The node is offline."],
  ])("tells why none could be shown for %s", async (why, reason) => {
    const user = userEvent.setup();
    show(
      events([
        ["ai_started"],
        ["ai_tool", "/images send"],
        ["error", JSON.stringify({ why }), 2],
        ["assistant", "Sorry."],
      ]),
    );
    await user.click(screen.getByText("tool call", { exact: false }));
    await user.click(screen.getByText("Couldn't show pictures"));
    expect(screen.getByText(reason, { exact: false })).toBeVisible();
    expect(document.body).not.toHaveTextContent(/[{}]|"why"/u);
  });

  it("tells it in an approval's card too", () => {
    const [asked, approved, failed] = events([
      ["approval_requested", '/images send {"images":["node 2: a.gif"]}'],
      ["approval_approved"],
      ["error", '{"why":"format"}'],
    ]);
    for (const event of [asked, approved, failed]) {
      if (event !== undefined) event.approvalId = 6n;
    }
    show([asked, approved, failed].filter((event) => event !== undefined));
    expect(screen.getByRole("article")).toHaveTextContent(
      "The file is not a PNG or JPEG picture.",
    );
    expect(screen.getByRole("article")).not.toHaveTextContent('"why"');
  });

  it("asks for a node's file as that, not as one from the web", () => {
    const nodes = [{ id: 2, scopes: 1, online: true, name: "Studio" }];
    const words = (text: string) => {
      const said = actionWords(text, nodes);
      return `${said?.label ?? ""} ${said?.where ?? ""}`;
    };
    expect(words('/images send {"images":["node 2: a.png","inline"]}')).toBe(
      "Get images from Studio and send them here",
    );
    expect(
      words('/images generate {"images":["example.com","node 9: b.png"]}'),
    ).toBe(
      "Get images from the web and an unknown node to make a picture from",
    );
    expect(words('/images send {"images":["example.com"]}')).toBe(
      "Get images from the web and send them here",
    );
  });
});

it("tells a bot's change of its image accounts by their names, in order", () => {
  const summary = manageSummary(
    {
      op: "set_image_accounts",
      body: {
        bot_id: 1n,
        images: { mode: "chosen", accounts: [5n, 3n] },
      },
    },
    {
      bots: [bot],
      nodes: [],
      devices: [],
      deviceId: 3n,
      accounts: new Map([[5, "Codex account Spare"]]),
    },
  );
  expect(summary.rows).toEqual([
    ["Bot", "Scout"],
    ["Pictures", "Codex account Spare, then Codex account 3"],
  ]);
});
