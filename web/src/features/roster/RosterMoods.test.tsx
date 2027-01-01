import { create } from "@bufbuild/protobuf";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { createRef, type ComponentProps } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { BotAvatar } from "../bots/BotAvatar";
import { SETTLED_MS } from "../chat/useMoods";
import type { Bot, ChatEvent, ChatRoom, ChatTree, Engine } from "../connection";
import type { JobIcon } from "../jobs/JobIcon";
import type { JobState } from "../jobs/jobs";
import { JobStore } from "../jobs/store";
import { JobsContext } from "../jobs/useJobs";
import { Roster } from "./Roster";

const drawn = vi.fn();

vi.mock(import("../bots/BotAvatar"), () => ({
  BotAvatar: ({ name, mood, alive }: ComponentProps<typeof BotAvatar>) => {
    drawn();
    return (
      <span
        data-avatar={`${name} ${mood ?? "idle"}${alive === true ? " alive" : ""}`}
      />
    );
  },
}));

vi.mock(import("../jobs/JobIcon"), () => ({
  JobIcon: ({ state }: ComponentProps<typeof JobIcon>) => (
    <span data-ring={state} />
  ),
}));

const bots: readonly Bot[] = [
  { id: 1, name: "Scout", sessionId: 10n },
  { id: 2, name: "Ada", sessionId: 20n },
  { id: 3, name: "Bo", sessionId: 30n },
];
const chat = (id: number, members: readonly number[] = []): ChatRoom => ({
  id,
  botId: 1,
  members,
  title: members.length > 0 ? "Crew" : "Plans",
  folderId: null,
  pinned: false,
  archived: false,
  activity: 1,
});
const direct = chat(10);
const crew = chat(10, [1, 2, 3]);

let cursor = 0n;

function event(
  kind: string,
  text = "",
  botId = 1n,
  approvalId = 0n,
): ChatEvent {
  cursor += 1n;
  return create(EventSchema, {
    cursor,
    kind,
    text,
    botId,
    approvalId,
    sessionId: 10n,
    actorId: 3n,
  });
}

const user = (botId = 1n) => event("user", "Hello", botId);
const started = (botId = 1n) => event("ai_started", "", botId);
const job = (id: number, state: JobState = "running") =>
  event("job_state", JSON.stringify({ id, state, started: 1, ended: 2 }));

interface Shown {
  readonly status?: Engine["status"];
  readonly asking?: ComponentProps<typeof Roster>["asking"];
  readonly events?: readonly ChatEvent[];
}

/** Shows a list with `room`, or all of `tree`, whose log then grows. */
function open(
  room: ChatRoom,
  before: readonly ChatEvent[] = [],
  tree: ChatTree = { chats: [room], folders: [], order: [] },
) {
  let events = before;
  const store = new JobStore("");
  store.take(events, 0);
  let shown: Shown = {};
  const engine = {
    error: null,
    deviceId: 3n,
    key: "",
    bots,
    nodes: [],
    defaultBrowser: false,
    devices: [],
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
  const refs = {
    selectedRef: createRef<HTMLButtonElement>(),
    searchRef: createRef<HTMLInputElement>(),
  };
  const actions = {
    onSelect: vi.fn(),
    onSelectMessage: vi.fn(),
    onNewChat: vi.fn(),
    onCreateBot: vi.fn(),
  };
  const view = () => (
    <JobsContext value={store}>
      <Roster
        engine={{ ...engine, status: shown.status ?? "online", events, tree }}
        tree={tree}
        selectedId={null}
        asking={shown.asking}
        {...refs}
        {...actions}
      />
    </JobsContext>
  );
  const { rerender } = render(view());
  return {
    log: (...more: readonly ChatEvent[]) => {
      events = [...events, ...more];
      act(() => {
        store.take(events, 0);
      });
      rerender(view());
    },
    show: (next: Shown) => {
      shown = { ...shown, ...next };
      events = next.events ?? events;
      rerender(view());
    },
  };
}

const pictures = () =>
  Array.from(
    screen
      .getByRole("list", { name: "Open chats" })
      .querySelectorAll<HTMLElement>("[data-avatar]"),
  );
const avatars = () => pictures().map((each) => each.dataset["avatar"]);
const row = (name: RegExp) => screen.getByRole("button", { name });
const rings = (of: HTMLElement) => of.querySelectorAll("[data-ring]").length;

const wait = (ms: number) => {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
};

beforeEach(() => {
  cursor = 0n;
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("the avatar of a direct chat's row", () => {
  it("moves while the bot works, and shows Done for a moment", () => {
    const { log } = open(direct, [user()]);
    expect(avatars()).toEqual(["Scout idle"]);
    const [picture] = pictures();
    log(started());
    expect(avatars()).toEqual(["Scout thinking alive"]);
    log(event("ai_delta", "Let me see"), event("ai_tool", "/time"));
    expect(avatars()).toEqual(["Scout working alive"]);
    log(event("result", "ok"));
    expect(avatars()).toEqual(["Scout thinking alive"]);
    log(event("assistant", "Let me see. Noon"));
    expect(avatars()).toEqual(["Scout done alive"]);
    wait(SETTLED_MS - 1);
    expect(avatars()).toEqual(["Scout done alive"]);
    wait(1);
    expect(avatars()).toEqual(["Scout idle"]);
    // Another picture in its place would cut its motion short.
    expect(pictures()).toEqual([picture]);
  });

  it.each([
    ["ai_cancelled", "stopped"],
    ["ai_failed", "blocked"],
  ])("holds still with what %s left", (kind, mood) => {
    const { log } = open(direct, [user(), started()]);
    log(event(kind, "interrupted"));
    expect(avatars()).toEqual([`Scout ${mood}`]);
    wait(SETTLED_MS);
    expect(avatars()).toEqual([`Scout ${mood}`]);
    log(user());
    expect(avatars()).toEqual(["Scout idle"]);
  });

  it("goes on at once with the turn of a message that waited", () => {
    const { log } = open(direct, [user(), started(), user()]);
    log(event("assistant", "Hi"), started());
    expect(avatars()).toEqual(["Scout thinking alive"]);
    wait(SETTLED_MS);
    expect(avatars()).toEqual(["Scout thinking alive"]);
    log(event("assistant", "Hi again"));
    expect(avatars()).toEqual(["Scout done alive"]);
  });

  it("holds still while a person has to act", () => {
    const { log, show } = open(direct, [user(), started()]);
    show({ asking: new Map([[10, new Set([1])]]) });
    expect(avatars()).toEqual(["Scout asking"]);
    log(event("approval_requested", "/run ls", 1n, 7n));
    expect(avatars()).toEqual(["Scout waiting"]);
    show({ asking: new Map() });
    log(event("approval_approved", "", 1n, 7n));
    expect(avatars()).toEqual(["Scout working alive"]);
  });

  it("shows no Done for a turn it did not see run to its end", () => {
    const turn = [user(), started(), event("assistant", "Hi")];
    const { log, show } = open(direct, turn);
    expect(avatars()).toEqual(["Scout idle"]);
    log(user(), started());
    show({ status: "offline" });
    expect(avatars()).toEqual(["Scout offline"]);
    log(event("assistant", "Hi"));
    show({ status: "online" });
    expect(avatars()).toEqual(["Scout idle"]);
  });

  it("follows a log read anew, and one that starts within a turn", () => {
    const { log, show } = open(direct, [user(), started()]);
    show({ events: [] });
    expect(avatars()).toEqual(["Scout idle"]);
    show({ events: [user(), started(), event("assistant", "Hi")] });
    expect(avatars()).toEqual(["Scout idle"]);
    show({ events: [event("ai_tool", "/time")] });
    expect(avatars()).toEqual(["Scout working alive"]);
    log(event("result", "ok"), event("ai_delta", "It is"));
    expect(avatars()).toEqual(["Scout thinking alive"]);
    log(event("assistant", "It is noon"));
    expect(avatars()).toEqual(["Scout done alive"]);
  });

  it("shows a command that ran without a turn", () => {
    const { log } = open(direct, [event("user", "/run ls")]);
    expect(avatars()).toEqual(["Scout working alive"]);
    log(event("result", "notes.md"));
    expect(avatars()).toEqual(["Scout done alive"]);
    wait(SETTLED_MS);
    expect(avatars()).toEqual(["Scout idle"]);
  });

  it("does not move for a guest at work", () => {
    const { show } = open(direct, [user(2n), started(2n)]);
    expect(avatars()).toEqual(["Scout idle"]);
    show({ asking: new Map([[10, new Set([2])]]) });
    expect(avatars()).toEqual(["Scout idle"]);
  });

  it("is not drawn again for each piece of a reply", () => {
    const { log } = open(direct, [
      user(),
      started(),
      event("ai_delta", "A long start of a reply. ".repeat(20)),
    ]);
    drawn.mockClear();
    log(event("ai_delta", "More"));
    log(event("ai_delta", "And more"));
    expect(drawn).not.toHaveBeenCalled();
  });
});

describe("a bot at work", () => {
  it("is the ring on the avatar, and only what waits or ended stands at the end", () => {
    const { log } = open(direct, [user(), started()]);
    const plans = row(/^Plans/u);
    expect(rings(plans)).toBe(1);
    expect(plans).toHaveAccessibleName(/Replying/u);
    expect(within(plans).getAllByTitle("Replying")).toHaveLength(1);
    log(event("approval_requested", "/run ls"));
    expect(rings(plans)).toBe(0);
    expect(within(plans).getByTitle("Needs approval")).toBeVisible();
  });
});

describe("background commands", () => {
  it("show their number and ring while the bot rests", () => {
    const { log } = open(direct, [user(), started(), event("assistant", "Hi")]);
    const plans = row(/^Plans/u);
    expect(rings(plans)).toBe(0);
    log(job(7), job(8));
    expect(avatars()).toEqual(["Scout idle"]);
    expect(rings(plans)).toBe(1);
    expect(plans).toHaveTextContent("2 tasks running · Hi");
    expect(plans).toHaveAccessibleDescription(/2 tasks running\./u);
    log(job(7, "succeeded"), job(8, "stopping"));
    expect(plans).toHaveTextContent("1 task running · Hi");
    log(job(8, "stopped"));
    expect(rings(plans)).toBe(0);
    expect(plans).not.toHaveTextContent(/running/u);
    expect(plans).not.toHaveAccessibleDescription(/running/u);
  });

  it("leave the line to a reply, not the ring", () => {
    const { log } = open(crew, [user(2n), job(7)]);
    const group = row(/^Crew/u);
    expect(group).toHaveTextContent("1 task running · ");
    expect(avatars()).toEqual(["Scout idle", "Ada idle"]);
    log(started(2n), event("ai_delta", "Let me see", 2n));
    expect(avatars()).toEqual(["Scout idle", "Ada thinking alive"]);
    expect(group).toHaveAccessibleName(/Replying/u);
    expect(group).toHaveTextContent("Ada: Let me see");
    expect(group).not.toHaveTextContent(/running/u);
    expect(group).toHaveAccessibleDescription(/1 task running\./u);
    expect(rings(group)).toBe(1);
  });

  it("change nothing about how the last action ended", () => {
    const { log } = open(direct, [
      event("user", "/run ls"),
      event("result", "notes.md"),
    ]);
    expect(row(/^Plans/u)).toHaveAccessibleName(/Done/u);
    log(job(7), job(7, "succeeded"));
    expect(row(/^Plans/u)).toHaveAccessibleName(/Done/u);
  });

  it("show on every closed folder over them, and on none that is open", () => {
    const filed = { ...direct, folderId: 6 };
    open(filed, [job(7), job(8)], {
      chats: [filed],
      folders: [
        { id: 5, title: "Work", archived: false },
        { id: 6, title: "Projects", archived: false, parentId: 5 },
      ],
      order: [],
    });
    const work = row(/^Work/u);
    expect(rings(work)).toBe(0);
    expect(work).not.toHaveAccessibleDescription();
    fireEvent.click(row(/^Projects/u));
    expect(rings(row(/^Projects/u))).toBe(1);
    expect(rings(work)).toBe(0);
    fireEvent.click(work);
    expect(rings(work)).toBe(1);
    expect(work).toHaveAccessibleDescription("2 tasks running");
  });

  it("draw only the row of their chat again", () => {
    const { log } = open(direct, [], {
      chats: [direct, { ...chat(11), title: "Notes" }],
      folders: [],
      order: [],
    });
    drawn.mockClear();
    log(job(7));
    expect(drawn).toHaveBeenCalledOnce();
  });
});

describe("the avatar of a group's row", () => {
  it("moves only the bot at work", () => {
    const { log } = open(crew, [user(2n)]);
    log(started(2n));
    expect(avatars()).toEqual(["Scout idle", "Ada thinking alive"]);
    log(event("ai_tool", "/time", 2n));
    expect(avatars()).toEqual(["Scout idle", "Ada working alive"]);
    log(event("assistant", "Hi", 2n));
    expect(avatars()).toEqual(["Scout idle", "Ada done alive"]);
    wait(SETTLED_MS);
    expect(avatars()).toEqual(["Scout idle", "Ada idle"]);
  });

  it("tells apart bots that answer at once", () => {
    const { log } = open(crew, [user(), started(), started(2n)]);
    expect(avatars()).toEqual(["Scout thinking alive", "Ada thinking alive"]);
    log(event("assistant", "Hi", 2n));
    expect(avatars()).toEqual(["Scout thinking alive", "Ada done alive"]);
    wait(SETTLED_MS);
    expect(avatars()).toEqual(["Scout thinking alive", "Ada idle"]);
    log(event("ai_cancelled"));
    expect(avatars()).toEqual(["Scout stopped", "Ada idle"]);
  });

  it("holds still for one the picture leaves out", () => {
    open(crew, [user(3n), started(3n)]);
    expect(avatars()).toEqual(["Scout idle", "Ada idle"]);
  });

  it("holds the one that waits for a person still, not the others", () => {
    const { log, show } = open(crew, [user(), started(), started(2n)]);
    show({ asking: new Map([[10, new Set([2])]]) });
    expect(avatars()).toEqual(["Scout thinking alive", "Ada asking"]);
    log(event("approval_requested", "/run ls", 1n, 7n));
    expect(avatars()).toEqual(["Scout waiting", "Ada asking"]);
    show({ status: "offline" });
    expect(avatars()).toEqual(["Scout offline", "Ada offline"]);
  });
});
