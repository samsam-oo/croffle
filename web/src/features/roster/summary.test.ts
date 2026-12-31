import { create } from "@bufbuild/protobuf";
import { describe, expect, it, vi } from "vitest";

import type { Bot, ChatRoom } from "../connection";
import {
  EventSchema,
  type Event,
} from "../../generated/croffle/v1/envelope_pb";
import { actionLabels } from "../chat/text";
import { activityOf } from "../chat/timeline";
import type { SharedThread } from "../people/threads";
import { summarize, Summaries } from "./summary";

vi.mock(import("../chat/timeline"), async (importOriginal) => {
  const original = await importOriginal();
  return { ...original, activityOf: vi.fn(original.activityOf) };
});

const DEVICE = 3n;
const bots: readonly Bot[] = [
  { id: 1, name: "Scout", sessionId: 11n },
  { id: 2, name: "Ada", sessionId: 12n },
  { id: 3, name: "Bo", sessionId: 13n },
];
const room: ChatRoom = {
  id: 20,
  botId: 1,
  members: [1, 2, 3],
  title: "Team",
  folderId: null,
  pinned: false,
  archived: false,
  activity: 0,
};

/** An event logged `cursor` seconds after the epoch. */
function event(cursor: number, kind: string, text = "", botId = 2n): Event {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    botId,
    sessionId: 20n,
    actorId: DEVICE,
    text,
    createdAtMs: BigInt(cursor * 1000),
  });
}

/** What the row says in words; the moods have tests of their own. */
const summary = (events: readonly Event[], among = bots, chat = room) => {
  const made = summarize(events, [chat], among, { deviceId: DEVICE });
  const shown = made.get(chat.id);
  if (shown === undefined) return undefined;
  const { state, preview, createdAtMs } = shown;
  return { state, preview, createdAtMs };
};

describe("summarize again as the log grows", () => {
  it("reads only the chat an event is of, and every chat for other names", () => {
    const direct: ChatRoom = { ...room, id: 21, members: [] };
    const last = new Summaries();
    const log = [
      event(1, "user", "Hello"),
      { ...event(2, "user", "Hi"), sessionId: 21n },
      event(3, "assistant", "Hello to you"),
    ];
    const read = (events: readonly Event[], among = bots) => {
      vi.mocked(activityOf).mockClear();
      const summaries = summarize(
        events,
        // The client replaces a chat's object with each activity in it.
        [{ ...room, activity: events.length }, direct],
        among,
        { deviceId: DEVICE },
        last,
      );
      return {
        summaries,
        made: vi.mocked(activityOf).mock.calls.length,
      };
    };
    const first = read(log);
    expect(first.made).toBe(2);

    const more = [...log, event(4, "user", "@Bo And now?")];
    const next = read(more);
    expect(next.made).toBe(1);
    expect(next.summaries.get(20)?.preview).toBe("You: @Bo And now?");
    expect(next.summaries.get(21)).toBe(first.summaries.get(21));

    // Nothing of the list changed, so none of it has to be drawn again.
    const other = { ...event(5, "user", "Elsewhere"), sessionId: 22n };
    const elsewhere = read([...more, other]);
    expect(elsewhere.made).toBe(0);
    expect(elsewhere.summaries).toBe(next.summaries);

    const renamed = read(
      log,
      bots.map((bot) => ({ ...bot, name: bot.id === 2 ? "Bea" : bot.name })),
    );
    expect(renamed.made).toBe(2);
    expect(renamed.summaries.get(20)?.preview).toBe("Bea: Hello to you");
  });
});

describe("summarize a chat with friends", () => {
  it("leads its latest post with who wrote it, also once that is known later", () => {
    const chat: ChatRoom = {
      ...room,
      botId: 0,
      members: [],
      room: "trip",
      lastMessage: {
        cursor: 5n,
        kind: "post",
        botId: 0n,
        actorId: 0n,
        author: "kai",
        authorBot: 0,
        text: "See you\nthere",
        createdAtMs: 5000n,
      },
    };
    const thread = {
      id: "trip",
      title: "Trip",
      avatar: "",
      summary: "",
      search: "",
      pending: false,
      unread: 0,
      log: {
        me: "lea",
        bot_id: null,
        revision: 1,
        room: {
          id: "trip",
          title: "Trip",
          host: "kai",
          status: "active",
          members: [
            { id: "lea", name: "Lea", bot: null, allow_bots: false },
            { id: "kai", name: "Kai", bot: null, allow_bots: false },
          ],
          messages: [],
        },
      },
    } satisfies SharedThread;
    const last = new Summaries();
    const read = (threads: readonly SharedThread[]) =>
      summarize(
        [],
        [chat],
        bots,
        { deviceId: DEVICE },
        last,
        undefined,
        threads,
      ).get(chat.id);
    expect(read([])?.preview).toBe("See you there");
    expect(read([thread])).toMatchObject({
      state: "idle",
      preview: "Kai: See you there",
      createdAtMs: 5000,
    });
    expect(read([{ ...thread, pending: true }])?.state).toBe("asking");
  });
});

describe("summarize a chat that got a notice", () => {
  const text = 'Notice from bot Bo (#3), chat "Site" (#30):\n\nBuild is green';

  it("keeps how the chat stands and its latest message", () => {
    const log = [
      event(1, "user", "Hello"),
      event(2, "ai_started", "1"),
      event(3, "ai_failed", "limited"),
    ];
    const before = summary(log);
    expect(before?.state).toBe("blocked");
    expect(summary([...log, event(4, "notice", text)])).toEqual(before);
  });
});

describe("summarize imported messages", () => {
  it("previews the original message and time, even when replay starts inside it", () => {
    const chat = { ...room, members: [] };
    const start = event(1, "import_assistant_part", "Original ", 1n);
    const end = event(2, "import_assistant", "answer", 1n);
    const expected = {
      state: "idle",
      preview: "Original answer",
      createdAtMs: 2000,
    };
    expect(summary([start, end], bots, chat)).toEqual(expected);
    expect(
      summary([end], bots, {
        ...chat,
        lastMessage: {
          kind: "assistant",
          cursor: end.cursor,
          actorId: DEVICE,
          botId: 1n,
          text: "Original answer",
          createdAtMs: end.createdAtMs,
        },
      }),
    ).toEqual(expected);
    expect(
      summary(
        [start, end, event(3, "import_user", "/run date", 1n)],
        bots,
        chat,
      ),
    ).toEqual({
      state: "idle",
      preview: `You: ${actionLabels.run}`,
      createdAtMs: 3000,
    });
  });
});

describe("summarize a chat with channel messages", () => {
  const received = event(3, "channel", "slack 1.1 in U0PERSON1\nsecret plan");
  const refused = event(4, "channel", "slack 1.1 failed Scout\nlimited");

  it("tells nothing of them, on their own or after the chat's own events", () => {
    expect(summary([received, refused])).toEqual({
      state: "idle",
      preview: null,
      createdAtMs: 0,
    });
    const own = [event(1, "user", "/run@2 ls"), event(2, "result", "notes.md")];
    const alone = summary(own);
    expect(alone?.state).toBe("done");
    expect(summary([...own, received, refused])).toEqual(alone);
  });
});

describe("summarize with members answering at once", () => {
  const start = [
    event(1, "user", "@Ada @Bo status?"),
    event(2, "ai_started", "1"),
    event(3, "ai_started", "1", 3n),
    event(4, "ai_delta", "Working on it"),
    event(5, "assistant", "All good", 3n),
  ];

  it("stays busy while one reply still streams after another ended", () => {
    expect(summary(start)).toEqual({
      state: "thinking",
      preview: "Bo: All good",
      createdAtMs: 5000,
    });
  });

  it("is blocked when any reply to the message failed, whichever ended last", () => {
    expect(summary([...start, event(6, "ai_failed", "unavailable")])).toEqual({
      state: "blocked",
      preview: "Bo: All good",
      createdAtMs: 5000,
    });
  });

  it("previews the reply that ended last, not the one that began last", () => {
    expect(summary([...start, event(6, "assistant", "Done")])).toEqual({
      state: "idle",
      preview: "Ada: Done",
      createdAtMs: 6000,
    });
  });

  it("keeps a later reply still being written over one that ended", () => {
    expect(
      summary([
        event(1, "user", "@Ada @Bo status?"),
        event(2, "ai_started", "1"),
        event(3, "ai_started", "1", 3n),
        event(4, "ai_delta", "Looking", 3n),
        event(5, "assistant", "Done"),
      ]),
    ).toEqual({
      state: "thinking",
      preview: "Bo: Looking",
      createdAtMs: 3000,
    });
  });

  it("labels a command after several mentions instead of quoting it", () => {
    const preview = summary([
      event(1, "user", "@Ada @Bo /write notes.txt\nsecret"),
    ])?.preview;
    expect(preview).toBe(`You: ${actionLabels.write}`);
  });

  it("tells members of the same name apart without their IDs", () => {
    const twins = bots.map((bot) =>
      bot.id === 1 ? bot : { ...bot, name: "Ada" },
    );
    const sent = event(1, "user", "@#3 status?");
    expect(summary([sent], twins)?.preview).toBe("You: @Ada (2) status?");
    expect(
      summary(
        [
          sent,
          event(2, "ai_started", "1", 3n),
          event(3, "assistant", "All good", 3n),
        ],
        twins,
      )?.preview,
    ).toBe("Ada (2): All good");
  });

  it("says another device sent a message without naming its record", () => {
    const sent = event(1, "user", "Any news?");
    sent.actorId = 41n;
    expect(summary([sent])?.preview).toBe("Another device: Any news?");
  });

  it("labels a command sent to a bot that was renamed since", () => {
    const sent = event(1, "user", "@Old Name /run cat secret");
    expect(summary([sent])?.preview).toBe(`You: ${actionLabels.run}`);
  });
});

describe("summarize messages with images", () => {
  const withImages = (sent: Event, imageCount: number): Event => {
    sent.imageCount = imageCount;
    return sent;
  };
  const asked = withImages(event(1, "user"), 1);
  const gallery = withImages(event(3, "assistant_images"), 3);

  it("counts them where there are no words, and quotes a caption", () => {
    expect(summary([asked])?.preview).toBe("You: 1 image");
    expect(summary([withImages(event(1, "user", "Look"), 2)])?.preview).toBe(
      "You: Look",
    );
    const turn = [asked, event(2, "ai_started", "1"), gallery];
    expect(summary(turn)).toEqual({
      state: "thinking",
      preview: "Ada: 3 images",
      createdAtMs: 3000,
    });
    expect(summary([...turn, event(4, "assistant")])).toEqual({
      state: "idle",
      preview: "Ada: 3 images",
      createdAtMs: 3000,
    });
  });

  it("counts files where there are no words, beside images too", () => {
    const sent = event(1, "user");
    sent.fileCount = 1;
    expect(summary([sent])?.preview).toBe("You: 1 file");
    sent.imageCount = 2;
    expect(summary([sent])?.preview).toBe("You: 2 images, 1 file");
    expect(
      summary([], bots, {
        ...room,
        lastMessage: {
          cursor: 1n,
          kind: "user",
          botId: 2n,
          actorId: DEVICE,
          createdAtMs: 500n,
          text: "",
          fileCount: 3,
        },
      })?.preview,
    ).toBe("You: 3 files");
  });

  it("previews the words of the reply once it ended after them", () => {
    expect(
      summary([
        asked,
        event(2, "ai_started", "1"),
        gallery,
        event(4, "assistant", "There"),
      ]),
    ).toMatchObject({ preview: "Ada: There", createdAtMs: 4000 });
  });

  it("counts those of the message the engine lists", () => {
    const listed = (kind: "user" | "assistant", text: string): ChatRoom => ({
      ...room,
      lastMessage: {
        cursor: 1n,
        kind,
        botId: 2n,
        actorId: DEVICE,
        createdAtMs: 500n,
        text,
        imageCount: 2,
      },
    });
    expect(summary([], bots, listed("user", ""))?.preview).toBe(
      "You: 2 images",
    );
    expect(summary([], bots, listed("assistant", ""))?.preview).toBe(
      "Ada: 2 images",
    );
    expect(summary([], bots, listed("assistant", "Maps"))?.preview).toBe(
      "Ada: Maps",
    );
  });
});

describe("summarize the time of the previewed message", () => {
  it("dates the message, not a later step without a preview", () => {
    expect(
      summary([event(1, "user", "/run@2 ls"), event(9, "result", "notes.md")]),
    ).toEqual({
      state: "done",
      preview: `You: ${actionLabels.run}`,
      createdAtMs: 1000,
    });
  });

  it("follows the log when a message was sent during a reply", () => {
    const log = [
      event(1, "user", "Status?"),
      event(2, "ai_started", "1"),
      event(3, "user", "And tomorrow?"),
      event(4, "assistant", "All good"),
    ];
    expect(summary(log)).toMatchObject({
      preview: "Ada: All good",
      createdAtMs: 4000,
    });
    expect(summary([...log, event(5, "user", "Thanks")])).toMatchObject({
      preview: "You: Thanks",
      createdAtMs: 5000,
    });
  });

  it("is unknown for a message logged without a time", () => {
    const sent = event(2, "user", "Any news?");
    sent.createdAtMs = 0n;
    expect(summary([event(1, "user", "Hello"), sent])).toEqual({
      state: "idle",
      preview: "You: Any news?",
      createdAtMs: 0,
    });
  });
});

describe("summarize text with hidden characters", () => {
  it("spells out what would be invisible or reorder the row", () => {
    const coder = "\u{1F469}\u200D\u{1F4BB}";
    const sent = event(
      1,
      "user",
      `gnp\u202Etxt\r\n\u2066 two\u200B\u0007 ${coder}`,
    );
    expect(summary([sent])?.preview).toBe(
      `You: gnpU+202Etxt U+2066 twoU+200BU+0007 ${coder}`,
    );
  });

  it("spells out a byte order mark, which also counts as white space", () => {
    const sent = event(1, "user", " \uFEFFHi\uFEFF there\uFEFF\n");
    expect(summary([sent])?.preview).toBe("You: U+FEFFHiU+FEFF thereU+FEFF");
  });

  it("stays short without cutting a spelled-out character", () => {
    const sent = event(1, "user", `x${"\u200B".repeat(50)}`);
    expect(summary([sent])?.preview).toBe(`You: x${"U+200B".repeat(19)}`);
  });

  it("spells them out in the name that leads a reply too", () => {
    const among = bots.map((bot) =>
      bot.id === 2 ? { ...bot, name: "A\u202Eda" } : bot,
    );
    expect(
      summary([event(1, "ai_started", "0"), event(2, "assistant", "Hi")], among)
        ?.preview,
    ).toBe("AU+202Eda: Hi");
  });
});

describe("summarize a chat whose messages are not in the log", () => {
  type Message = NonNullable<ChatRoom["lastMessage"]>;
  const listed = (message: Partial<Message>, among = bots): ChatRoom => ({
    ...room,
    members: among.map((bot) => bot.id),
    lastMessage: {
      cursor: 1n,
      kind: "user",
      botId: 2n,
      actorId: DEVICE,
      createdAtMs: 500n,
      text: "",
      ...message,
    },
  });

  it("previews the listed reply, named and dated", () => {
    const chat = listed({
      kind: "assistant",
      actorId: 0n,
      text: "All\n\u202Egood",
    });
    expect(summary([], bots, chat)).toEqual({
      state: "idle",
      preview: "Ada: All U+202Egood",
      createdAtMs: 500,
    });
    expect(summary([], bots, { ...chat, botId: 2, members: [] })?.preview).toBe(
      "All U+202Egood",
    );
  });

  it("tells members of the same name apart", () => {
    const twins = bots.map((bot) =>
      bot.id === 1 ? bot : { ...bot, name: "Ada" },
    );
    const reply = listed({ kind: "assistant", botId: 3n, text: "Hi" }, twins);
    expect(summary([], twins, reply)?.preview).toBe("Ada (2): Hi");
    const sent = listed({ text: "@#3 status?" }, twins);
    expect(summary([], twins, sent)?.preview).toBe("You: @Ada (2) status?");
  });

  it("keeps to the log once it has a message of the chat", () => {
    const chat = listed({ cursor: 9n, text: "Listed" });
    expect(summary([event(2, "user", "Logged")], bots, chat)).toEqual({
      state: "idle",
      preview: "You: Logged",
      createdAtMs: 2000,
    });
  });

  describe("with a reply split at a tool call and stored in parts", () => {
    const log = [
      event(1, "user", "Status?"),
      event(2, "ai_started", "1"),
      event(3, "ai_delta", "Let me check."),
      event(4, "ai_boundary", "13"),
      event(5, "ai_tool", "/run@2 ls"),
      event(6, "result", "notes.md"),
      event(7, "ai_delta", " All good today."),
      event(8, "assistant_part", "Let me check."),
      event(9, "assistant_part", " All good"),
      event(10, "assistant", " today."),
    ];
    const chat = listed({
      cursor: 10n,
      kind: "assistant",
      actorId: 0n,
      createdAtMs: 10_000n,
      text: "All good today.",
    });
    const whole = {
      state: "idle",
      preview: "Ada: All good today.",
      createdAtMs: 10_000,
    };

    it("tells the same live, listed only, and after a clipped replay", () => {
      expect(summary(log)).toEqual(whole);
      expect(summary([], bots, chat)).toEqual(whole);
      for (let from = 0; from < log.length; from += 1) {
        expect(summary(log.slice(from), bots, chat)).toEqual(whole);
      }
    });

    it("shows what a clipped replay has when nothing is listed for it", () => {
      const rest = { ...whole, preview: "Ada: today." };
      expect(summary(log.slice(9))).toEqual(rest);
      const stale = listed({ cursor: 1n, text: "Status?" });
      expect(summary(log.slice(9), bots, stale)).toEqual(rest);
    });

    it("keeps the words before the call while the turn runs", () => {
      const earlier = listed({ kind: "assistant", text: "Old reply" });
      expect(summary(log.slice(0, 6), bots, earlier)).toEqual({
        state: "thinking",
        preview: "Ada: Let me check.",
        createdAtMs: 2000,
      });
    });
  });

  it.each([
    [
      "a tool call after its last words",
      [
        event(3, "ai_boundary", "5"),
        event(4, "ai_tool", "/run@2 ls"),
        event(5, "ai_boundary", "11"),
        event(6, "ai_tool", "/run@2 ls"),
        event(7, "assistant", "First Last."),
      ],
      "Last.",
    ],
    [
      "a steering message",
      [
        event(3, "user", "And tomorrow?"),
        event(4, "ai_steered", "3:6"),
        event(5, "assistant", "😀 비.\n내일은 맑아요."),
      ],
      "내일은 맑아요.",
    ],
    [
      "a steering message no longer in the log",
      [event(4, "ai_steered", "3:6"), event(5, "assistant", "Today.Tomorrow.")],
      "Tomorrow.",
    ],
    [
      "a boundary without a step",
      [event(3, "ai_boundary", "5"), event(4, "assistant", "First and last.")],
      "First and last.",
    ],
    [
      "members brought in, which the chat does not show",
      [
        event(3, "ai_boundary", "5"),
        event(4, "ai_tool", "/room call 1 3"),
        event(5, "result", "ok"),
        event(6, "assistant", "First and last."),
      ],
      "First and last.",
    ],
  ])("previews a reply with %s", (_case, turn, words) => {
    const log = [event(1, "user", "Hi"), event(2, "ai_started", "1"), ...turn];
    expect(summary(log)?.preview).toBe(`Ada: ${words}`);
  });

  it("previews the listed message beside logged steps without one", () => {
    const chat = listed({ text: "/run ls" });
    expect(summary([event(2, "result", "notes.md")], bots, chat)).toEqual({
      state: "done",
      preview: `You: ${actionLabels.run}`,
      createdAtMs: 500,
    });
  });

  it.each([
    ["a path cut before its line ends", `/write ${"p".repeat(113)}`, "write"],
    ["a cut path after mentions", "@Ada @Bo /write@2 secret", "write"],
    ["arguments left out", "@Ada /run@2", "run"],
    ["a cut object", "/computer secret", "computer"],
    ["a mention of a renamed bot", "@Old Name /read secret", "read"],
  ] as const)("labels a command with %s", (_case, text, verb) => {
    expect(summary([], bots, listed({ text }))?.preview).toBe(
      `You: ${actionLabels[verb]}`,
    );
  });

  it("quotes a message that only mentions a command", () => {
    const chat = listed({ text: "What does /run do?" });
    expect(summary([], bots, chat)?.preview).toBe("You: What does /run do?");
  });

  it("has nothing to show or date for a message of white space alone", () => {
    expect(summary([], bots, listed({ text: " \t\n" }))).toEqual({
      state: "idle",
      preview: null,
      createdAtMs: 0,
    });
  });
});

describe("summarize a reply in Markdown", () => {
  const plain = (text: string) =>
    summary([event(1, "assistant", text, 1n)], bots, { ...room, members: [] })
      ?.preview;

  it("leaves out its marks", () => {
    expect(
      plain("## Plan\n\n- **Ship** it _today_\n- [ ] See [the log](/a/b)"),
    ).toBe("Plan Ship it today See the log");
    expect(plain("> Quoted\n\n---\n1. ~~One~~ ![a map](x.png)")).toBe(
      "Quoted 1. One a map",
    );
    expect(plain("| Name | Size |\n|:---|---:|\n| a | 2 |")).toBe(
      "Name | Size a | 2",
    );
  });

  it("keeps what only looks like marks, and code as it is", () => {
    expect(plain("2 * 3 ** 4 in snake_case_names")).toBe(
      "2 * 3 ** 4 in snake_case_names",
    );
    expect(plain("Run `npm run **all**` first")).toBe(
      "Run npm run **all** first",
    );
    expect(plain("```sh\nls -a\n```")).toBe("ls -a");
  });
});

describe("summarize direct references and historical guests", () => {
  const chat: ChatRoom = { ...room, members: [] };

  it.each([
    [1n, "@#2 and you?", "@Ada and you?"],
    [1n, "안녕@#2, 의견은?", "안녕@Ada, 의견은?"],
    [1n, "@#2 /run secret", "@Ada /run secret"],
    [1n, "@all @#99 and you?", "@all @#99 and you?"],
    [2n, "@#2 and you?", "@Ada and you?"],
  ] as const)(
    "names references to bot %s in live, imported and listed text %s",
    (botId, text, shown) => {
      const preview = `You: ${shown}`;
      expect(
        summary([event(1, "user", text, botId)], bots, chat)?.preview,
      ).toBe(preview);
      expect(
        summary([event(1, "import_user", text, botId)], bots, chat)?.preview,
      ).toBe(preview);
      expect(
        summary([], bots, {
          ...chat,
          archived: true,
          lastMessage: {
            cursor: 1n,
            kind: "user",
            botId,
            actorId: DEVICE,
            createdAtMs: 1000n,
            text,
          },
        })?.preview,
      ).toBe(preview);
    },
  );

  it("names the guest of a reply, never the chat's own bot", () => {
    const own = [
      event(1, "user", "Hello", 1n),
      event(2, "assistant", "Hi", 1n),
    ];
    expect(summary(own, bots, chat)?.preview).toBe("Hi");
    const asked = event(3, "user", "@#2 and you?", 2n);
    expect(summary([...own, asked], bots, chat)?.preview).toBe(
      "You: @Ada and you?",
    );
    expect(
      summary([...own, asked, event(4, "assistant", "Me too", 2n)], bots, chat)
        ?.preview,
    ).toBe("Ada: Me too");
  });

  it("labels a command to a guest, also one renamed since, and quotes text", () => {
    const preview = (text: string, botId: bigint) =>
      summary([event(1, "user", text, botId)], bots, chat)?.preview;
    expect(preview("@Ada /run ls", 2n)).toBe(`You: ${actionLabels.run}`);
    expect(preview("@Bea /run ls", 2n)).toBe(`You: ${actionLabels.run}`);
    expect(preview("@Ada /run ls", 1n)).toBe("You: @Ada /run ls");
  });
});
