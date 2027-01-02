import { create } from "@bufbuild/protobuf";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { answered, ran } from "../../test/schedules";
import { openOptions, pickOption } from "../../test/select";
import { findPage, pageBack, queryPage } from "../../test/settings";
import type { Bot, ChatEvent, ChatRoom, ChatTree } from "../connection";
import { changed as invalidate } from "../connection/changes";
import { SettingsDialog } from "../settings/SettingsDialog";
import { ChatSchedules } from "./ChatSchedules";
import { HERE, tomorrow, weekdayOf } from "./words";

const KEY = "fake-device-key-for-tests-only";
const PATH = "/settings/schedules";
const MINUTE = 60_000;

const BOTS: readonly Bot[] = [
  { id: 1, name: "Helper", sessionId: 11n },
  { id: 2, name: "Second", sessionId: 12n },
];

function room(
  id: number,
  botId: number,
  title: string,
  fields: Partial<ChatRoom> = {},
): ChatRoom {
  return {
    id,
    botId,
    members: [],
    title,
    folderId: null,
    pinned: false,
    archived: false,
    activity: 0,
    ...fields,
  };
}

const TREE: ChatTree = {
  folders: [{ id: 5, title: "Old", archived: true }],
  chats: [
    room(21, 1, "Reports", { activity: 4 }),
    room(22, 1, "Put away", { archived: true }),
    room(23, 1, "In an old folder", { folderId: 5 }),
    room(24, 2, "Team", { members: [2, 1], activity: 9 }),
    room(25, 2, "Not of Helper", { activity: 9 }),
    room(11, 1, "General"),
    room(12, 2, "General"),
  ],
};

/** The engine's schedules, and what it answers instead when that is set. */
const engine = {
  schedules: [] as ReturnType<typeof answered>[],
  runs: [] as unknown[],
  calls: [] as unknown[],
  reads: 0,
  read: null as (() => Promise<Response>) | null,
  write: null as (() => Promise<Response>) | null,
};

const refusal = (status: number, error: string) => () =>
  Promise.resolve(Response.json({ error }, { status }));

beforeEach(() => {
  Object.assign(engine, {
    schedules: [answered()],
    runs: [],
    calls: [],
    reads: 0,
    read: null,
    write: null,
  });
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (path === "/api/chat/auto-organize" && init.method !== "POST") {
      return Promise.resolve(Response.json({ enabled: true }));
    }
    if (path !== "/api/schedules") {
      return Promise.resolve(new Response(null, { status: 404 }));
    }
    if (typeof init.body !== "string") {
      engine.reads += 1;
      return (
        engine.read?.() ??
        Promise.resolve(Response.json({ schedules: engine.schedules }))
      );
    }
    const body = JSON.parse(init.body) as Record<string, unknown>;
    if (body["op"] === "runs") {
      return Promise.resolve(Response.json({ runs: engine.runs }));
    }
    engine.calls.push(body);
    if (engine.write !== null) return engine.write();
    if (body["op"] === "create") {
      const made = answered({ id: 90, text: body["text"] });
      engine.schedules = [...engine.schedules, made];
      return Promise.resolve(Response.json(made));
    }
    if (body["op"] === "cancel") {
      engine.schedules = engine.schedules.filter(({ id }) => id !== body["id"]);
      return Promise.resolve(
        Response.json({ id: body["id"], cancelled: true }),
      );
    }
    const changed = {
      ...engine.schedules.find(({ id }) => id === body["id"]),
      ...(body["op"] === "pause" ? { paused: true } : {}),
      ...(body["op"] === "resume" ? { paused: false } : {}),
      ...(body["op"] === "run" ? { requested: true } : {}),
      ...(typeof body["text"] === "string" ? { text: body["text"] } : {}),
      ...(typeof body["new_chat"] === "boolean"
        ? { new_chat: body["new_chat"] }
        : {}),
    } as ReturnType<typeof answered>;
    engine.schedules = engine.schedules.map((schedule) =>
      schedule.id === changed.id ? changed : schedule,
    );
    return Promise.resolve(Response.json(changed));
  });
});

const none = () => undefined;

function Settings({
  events = [],
  online = true,
  tree = TREE,
}: {
  readonly events?: readonly ChatEvent[];
  readonly online?: boolean;
  readonly tree?: ChatTree;
}) {
  return (
    <SettingsDialog
      telemetry={{
        state: null,
        saving: false,
        failed: false,
        choose: none,
        answer: none,
        refresh: none,
      }}
      notifications={{
        platform: "ios",
        online: true,
        gateway: null,
        on: false,
        banner: null,
        dismiss: none,
        hold: none,
        switching: null,
        problem: null,
        test: null,
        choose: none,
        sendTest: none,
        refresh: none,
      }}
      engineKey={KEY}
      bots={BOTS}
      events={events}
      aiRevision={0n}
      approvalsRevision={0n}
      permissionsRevision={0n}
      askingRevision={0n}
      learningRevision={0n}
      imagesRevision={0n}
      mcpRevision={0n}
      integrationsRevision={0n}
      channelsRevision={0n}
      theme="light"
      onChooseTheme={none}
      nodesEngine={{
        status: "online",
        error: null,
        key: KEY,
        nodes: [],
        devices: [],
        grant: vi.fn(),
        revoke: vi.fn(),
      }}
      deviceProps={{
        devices: [],
        currentId: null,
        onRevoke: none,
        disabled: false,
      }}
      tree={tree}
      changeTree={undefined}
      online={online}
    />
  );
}

function openAt(path: string, props: Parameters<typeof Settings>[0] = {}) {
  window.history.replaceState(null, "", path);
  const user = userEvent.setup();
  return { user, ...render(<Settings {...props} />) };
}

const button = (name: string | RegExp) => screen.findByRole("button", { name });
const row = (text: string) => button(new RegExp(`^${text}`));
const gone = (name: string) =>
  waitFor(() => {
    expect(queryPage(name)).toBeNull();
  });

async function travel(go: () => void) {
  await act(async () => {
    const arrived = new Promise((resolve) => {
      window.addEventListener("popstate", resolve, { once: true });
    });
    go();
    await arrived;
  });
}

const changed = (cursor: bigint) =>
  create(EventSchema, { cursor, kind: "schedules_changed" });

describe("the list of schedules", () => {
  it("is found by a search and opens each schedule at its own address", async () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const { user } = openAt("/settings");
    await user.type(await screen.findByRole("searchbox"), "routine");
    await user.keyboard("{Enter}");
    expect(window.location.pathname).toBe(`${PATH}/items/schedules`);

    await user.click(await row("Sum up the news."));
    expect(window.location.pathname).toBe(`${PATH}/7`);
    expect(await findPage("Scheduled prompt")).toHaveTextContent("Next run");
    await travel(() => {
      window.history.back();
    });
    await gone("Scheduled prompt");
    expect(window.location.pathname).toBe(`${PATH}/items/schedules`);
    expect(await row("Sum up the news.")).toHaveFocus();
  });

  it("keeps the bot chosen behind an open schedule", async () => {
    engine.schedules = [
      answered(),
      answered({ id: 8, bot_id: 2, session_id: 25, text: "Of the second." }),
    ];
    const { user } = openAt(PATH);
    await row("Sum up the news.");
    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Bot" }),
      "Second",
    );
    expect(window.location.pathname).toBe(`${PATH}/bots/2`);
    expect(screen.queryByText("Sum up the news.")).toBeNull();
    await user.click(await row("Of the second."));
    expect(screen.queryByText("Sum up the news.")).toBeNull();
    await user.click(pageBack());
    await gone("Scheduled prompt");
    expect(window.location.pathname).toBe(`${PATH}/bots/2`);
    expect(screen.queryByText("Sum up the news.")).toBeNull();
  });

  it("offers a first schedule for a bot without any", async () => {
    const { user } = openAt(`${PATH}/bots/2`);
    expect(
      await screen.findByText("No schedules for Second yet."),
    ).toBeVisible();
    await user.click(await button("New schedule"));
    expect(
      within(await findPage("New schedule")).getByRole("combobox", {
        name: "Bot",
      }),
    ).toHaveTextContent("Second");
  });

  it("shows a channel by its platform, not as a chat", async () => {
    engine.schedules = [
      answered({
        session_id: 900,
        channel: { provider: "discord", name: "Team" },
        last_run: ran({ session_id: 900 }),
      }),
      answered({
        id: 8,
        text: "No longer connected.",
        session_id: 901,
        channel: { provider: "unknown", name: "Old" },
      }),
    ];
    engine.runs = [ran({ session_id: 900 })];
    const { user } = openAt(PATH);
    expect(await row("No longer connected.")).toHaveTextContent(
      "Helper · Channel · Old",
    );
    const shown = await row("Sum up the news.");
    expect(shown).toHaveTextContent("Helper · Discord · Team");
    await user.click(shown);
    const detail = within(await findPage("Scheduled prompt"));
    expect(detail.getByText("Discord · Team")).toBeVisible();
    expect(await detail.findByText("Done")).toBeVisible();
    expect(detail.queryByRole("button", { name: /Done|Open chat/ })).toBeNull();
    expect(detail.queryByRole("group", { name: "Runs in" })).toBeNull();
    await user.click(detail.getByRole("button", { name: "Edit" }));
    expect(
      within(await findPage("Edit schedule")).queryByRole("group", {
        name: "Runs in",
      }),
    ).toBeNull();
  });

  it("says when an older engine has no list, and loads it on a retry", async () => {
    engine.read = () => Promise.resolve(new Response(null, { status: 405 }));
    const { user } = openAt(PATH);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not load the schedules.",
    );
    expect(await button("New schedule")).toBeDisabled();
    engine.read = null;
    await user.click(await button("Try again"));
    expect(await row("Sum up the news.")).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("closes a schedule that is gone, and says so", async () => {
    openAt(`${PATH}/77`);
    expect(
      await screen.findByText("That schedule ended or was deleted."),
    ).toBeVisible();
    // The address follows in an effect after the sentence.
    await waitFor(() => {
      expect(window.location.pathname).toBe(PATH);
    });
  });
});

describe("staying up to date", () => {
  it("reads again on the event, keeps the list meanwhile, and on a failure", async () => {
    const { rerender } = openAt(PATH);
    await row("Sum up the news.");
    expect(engine.reads).toBe(1);

    let finish: (response: Response) => void = none;
    engine.read = () =>
      new Promise((resolve) => {
        finish = resolve;
      });
    rerender(<Settings events={[changed(5n)]} />);
    expect(engine.reads).toBe(2);
    expect(await row("Sum up the news.")).toBeVisible();
    await act(async () => {
      finish(Response.json({ schedules: [answered({ text: "Edited." })] }));
      await Promise.resolve();
    });
    expect(await row("Edited.")).toBeVisible();

    engine.read = refusal(503, "unavailable");
    rerender(<Settings events={[changed(5n), changed(6n)]} />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not refresh the schedules.",
    );
    expect(await row("Edited.")).toBeVisible();
  });

  it("refreshes on scoped changes and visibility, without periodic reads", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      openAt(PATH);
      await row("Sum up the news.");
      const visibility = vi.spyOn(document, "visibilityState", "get");
      visibility.mockReturnValue("hidden");
      await act(() => vi.advanceTimersByTimeAsync(MINUTE));
      expect(engine.reads).toBe(1);
      visibility.mockReturnValue("visible");
      fireEvent(document, new Event("visibilitychange"));
      expect(engine.reads).toBe(2);
      await act(() => vi.advanceTimersByTimeAsync(15_000));
      expect(engine.reads).toBe(2);
      await act(async () => {
        invalidate(KEY, [RpcMethod.USAGE_GET]);
        await Promise.resolve();
      });
      expect(engine.reads).toBe(2);
      await act(async () => {
        invalidate(KEY, [RpcMethod.SCHEDULES_GET]);
        invalidate(KEY, [RpcMethod.SCHEDULES_GET]);
        await Promise.resolve();
      });
      expect(engine.reads).toBe(3);
    } finally {
      vi.useRealTimers();
    }
  });

  it("changes nothing while offline and reads again after a reconnect", async () => {
    const { user, rerender } = openAt(PATH);
    await user.click(await row("Sum up the news."));
    rerender(<Settings online={false} />);
    const detail = within(await findPage("Scheduled prompt"));
    for (const name of ["Run now", "Pause", "Edit", "New chat each time"]) {
      expect(detail.getByRole("button", { name })).toBeDisabled();
    }
    expect(
      detail.getByText("Connect to the engine to change schedules."),
    ).toBeVisible();
    engine.schedules = [answered({ text: "Edited." })];
    rerender(<Settings />);
    expect(await detail.findByText("Edited.")).toBeVisible();
  });
});

describe("one schedule", () => {
  it("pauses and resumes, with the focus on the button that took its place", async () => {
    const { user } = openAt(`${PATH}/7`);
    await user.click(await button("Pause"));
    expect(await button("Resume")).toHaveFocus();
    await user.click(await button("Resume"));
    expect(await button("Pause")).toHaveFocus();
    expect(engine.calls).toEqual([
      { op: "pause", id: 7 },
      { op: "resume", id: 7 },
    ]);
  });

  it("tells what to do when a one-time schedule has passed", async () => {
    engine.schedules = [answered({ repeat: "once", paused: true })];
    engine.write = refusal(409, "conflict");
    const { user } = openAt(`${PATH}/7`);
    await user.click(await button("Resume"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Its time has passed. Edit it to choose another, or run it now.",
    );
    expect(await button("Run now")).toBeEnabled();
  });

  it("asks for one run and follows it until it has ended", async () => {
    const { user, rerender } = openAt(`${PATH}/7`);
    await user.click(await button("Run now"));
    await user.click(await button("Starting…"));
    expect(engine.calls).toEqual([{ op: "run", id: 7 }]);

    const run = ran({ outcome: "running", manual: true });
    engine.runs = [run];
    engine.schedules = [answered({ last_run: run })];
    rerender(<Settings events={[changed(5n)]} />);
    expect(await button("Running…")).toBeVisible();
    expect(await screen.findByText("Started with Run now")).toBeVisible();

    engine.runs = [ran({ outcome: "failed", fault: "unauthorized" })];
    engine.schedules = [
      answered({ last_run: ran({ outcome: "failed", fault: "unauthorized" }) }),
    ];
    rerender(<Settings events={[changed(5n), changed(6n)]} />);
    expect(await button("Run now")).toBeVisible();
    expect(await button(/Failed$/)).toHaveTextContent(
      "No AI account could answer.",
    );
  });

  it("opens the chat of a run at its first message, and its own chat", async () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    engine.schedules = [answered({ session_id: 21, last_run: ran() })];
    engine.runs = [ran(), ran({ id: 39, session_id: 21, cursor: 150 })];
    const { user } = openAt(`${PATH}/7`);
    const runs = await screen.findByRole("region", { name: "Recent runs" });
    await waitFor(() => {
      expect(within(runs).getAllByRole("listitem")).toHaveLength(2);
    });
    const [, older] = within(runs).getAllByRole("button");
    await user.click(older ?? runs);
    expect(window.location.pathname).toBe("/chats/21/messages/150");
    await travel(() => {
      window.history.back();
    });
    await user.click(await button("Open chat Reports · Helper"));
    expect(window.location.pathname).toBe("/chats/21");
  });

  it("names a chat before its bot, and the bot once", async () => {
    engine.schedules = [
      answered({ text: "Titled.", session_id: 21 }),
      answered({ id: 8, text: "Untitled.", session_id: 11 }),
      answered({ id: 9, text: "Together.", session_id: 24 }),
      answered({
        id: 10,
        text: "Linked.",
        session_id: 900,
        channel: { provider: "discord", name: "Helper" },
      }),
    ];
    openAt(PATH);
    expect(await row("Titled.")).toHaveTextContent(/Reports · Helper$/u);
    expect(await row("Untitled.")).toHaveTextContent(/Helper$/u);
    expect(await row("Untitled.")).not.toHaveTextContent(/· Helper$/u);
    expect(await row("Together.")).toHaveTextContent(/Helper · Team$/u);
    expect(await row("Linked.")).toHaveTextContent(
      /Helper · Discord · Helper$/u,
    );
  });

  it("asks before it deletes, then closes and focuses the page", async () => {
    const { user } = openAt(PATH);
    await user.click(await row("Sum up the news."));
    await user.click(await button("More actions"));
    await user.click(screen.getByRole("menuitem"));
    expect(await button("Keep")).toHaveFocus();
    expect(engine.calls).toEqual([]);
    await user.click(await button("Delete schedule"));
    await gone("Scheduled prompt");
    expect(engine.calls).toEqual([{ op: "cancel", id: 7 }]);
    expect(window.location.pathname).toBe(PATH);
    expect(screen.getByText("No schedules yet.")).toBeVisible();
    expect(screen.queryByText(/ended or was deleted/)).toBeNull();
    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "Schedules" })).toHaveFocus();
    });
  });

  it("changes where it runs at once, unless it was changed elsewhere", async () => {
    const { user } = openAt(`${PATH}/7`);
    await user.click(await button("New chat each time"));
    expect(engine.calls).toEqual([
      { op: "update", id: 7, revision: 3, new_chat: true },
    ]);
    expect(await button("New chat each time")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    engine.write = refusal(409, "conflict");
    await user.click(await button("Existing chat"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The schedule was changed elsewhere. Try again.",
    );
    expect(await button("New chat each time")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });
});

describe("a new schedule", () => {
  const day = tomorrow();

  async function write(user: UserEvent, text = " Water the plants. ") {
    const form = within(await findPage("New schedule"));
    await user.type(form.getByRole("textbox", { name: "Prompt" }), text);
    return form;
  }

  it.each([
    [null, { repeat: "daily", time: "09:00", zone: HERE }],
    ["Weekdays", { repeat: "weekdays", time: "09:00", zone: HERE }],
    [
      "Every week",
      { repeat: "weekly", weekday: weekdayOf(day), time: "09:00", zone: HERE },
    ],
    ["Once", { repeat: "once", at: `${day}T09:00:00`, zone: HERE }],
  ])("sends the rule %s with everything else preset", async (rule, timing) => {
    const { user } = openAt(PATH);
    await user.click(await button("New schedule"));
    const form = await write(user);
    if (rule !== null) {
      await pickOption(
        user,
        form.getByRole("combobox", { name: "Repeat" }),
        rule,
      );
    }
    await user.click(form.getByRole("button", { name: "Create schedule" }));
    await gone("New schedule");
    expect(engine.calls).toEqual([
      {
        op: "create",
        bot_id: 1,
        session_id: 11,
        text: "Water the plants.",
        timing,
        new_chat: false,
      },
    ]);
    expect(window.location.pathname).toBe(PATH);
    expect(await row("Water the plants.")).toBeVisible();
    expect(await button("New schedule")).toHaveFocus();
  });

  it("offers the bot's chats that are shown, its main one chosen", async () => {
    const { user } = openAt(`${PATH}/new`);
    const form = await write(user);
    const chat = form.getByRole("combobox", { name: "Chat" });
    expect(chat).toHaveTextContent("Main chat");
    const options = await openOptions(user, chat);
    expect(options.map(({ textContent }) => textContent)).toEqual([
      "Main chat",
      "Team",
      "Reports",
    ]);
    await pickOption(user, chat, "Team");
    await user.click(form.getByRole("button", { name: "New chat each time" }));
    await user.click(form.getByRole("button", { name: "Create schedule" }));
    await gone("New schedule");
    expect(engine.calls).toMatchObject([{ session_id: 24, new_chat: true }]);
  });

  it("says at its field what is missing or has passed", async () => {
    const { user } = openAt(`${PATH}/new`);
    const form = within(await findPage("New schedule"));
    expect(form.queryByRole("alert")).toBeNull();
    const submit = form.getByRole("button", { name: "Create schedule" });
    await user.click(submit);
    expect(form.getByRole("alert")).toHaveTextContent(
      "Write what Helper should do.",
    );
    expect(form.getByRole("textbox", { name: "Prompt" })).toHaveFocus();
    fireEvent.change(form.getByRole("textbox", { name: "Prompt" }), {
      target: { value: "가".repeat(700) },
    });
    await user.click(submit);
    expect(form.getByRole("alert")).toHaveTextContent("2,048 bytes");
    await user.clear(form.getByRole("textbox", { name: "Prompt" }));
    await write(user);
    await pickOption(
      user,
      form.getByRole("combobox", { name: "Repeat" }),
      "Once",
    );
    fireEvent.change(form.getByLabelText("Date"), {
      target: { value: "2020-02-03" },
    });
    await user.click(submit);
    expect(form.getByRole("alert")).toHaveTextContent(
      "Choose a time that is still to come.",
    );
    expect(form.getByLabelText("Date")).toHaveFocus();
    expect(engine.calls).toEqual([]);
  });

  it("keeps what was entered when the chat has no room for another", async () => {
    engine.write = refusal(429, "limited");
    const { user } = openAt(`${PATH}/new`);
    const form = await write(user);
    await user.click(form.getByRole("button", { name: "Create schedule" }));
    expect(await form.findByRole("alert")).toHaveTextContent(
      "This chat already has 64 schedules.",
    );
    expect(form.getByRole("textbox", { name: "Prompt" })).toHaveValue(
      " Water the plants. ",
    );
  });
});

describe("editing", () => {
  it("keeps a rule it does not offer, and sends only the new text", async () => {
    engine.schedules = [
      answered({ repeat: "cron", cron: "15 8 15 */3 *", new_chat: true }),
    ];
    const { user } = openAt(`${PATH}/7`);
    await user.click(await button("Edit"));
    expect(window.location.pathname).toBe(`${PATH}/7/edit`);
    const form = within(await findPage("Edit schedule"));
    expect(form.getByRole("combobox", { name: "Repeat" })).toHaveTextContent(
      "Cron 15 8 15 */3 *",
    );
    expect(form.queryByLabelText("Time")).toBeNull();
    await user.type(form.getByRole("textbox"), " Briefly.");
    await user.click(form.getByRole("button", { name: "Save" }));
    expect(await findPage("Scheduled prompt")).toHaveTextContent(
      "Sum up the news. Briefly.",
    );
    expect(engine.calls).toEqual([
      {
        op: "update",
        id: 7,
        revision: 3,
        text: "Sum up the news. Briefly.",
      },
    ]);
    expect(window.location.pathname).toBe(`${PATH}/7`);
  });

  it("asks before closing drops what was changed, and only then", async () => {
    const { user } = openAt(PATH);
    await user.click(await button("New schedule"));
    await findPage("New schedule");
    await user.keyboard("{Escape}");
    await gone("New schedule");
    await user.click(await button("New schedule"));
    await user.type(
      within(await findPage("New schedule")).getByRole("textbox"),
      "Water the plants.",
    );
    await user.keyboard("{Escape}");
    await user.click(await button("Keep editing"));
    expect(
      within(await findPage("New schedule")).getByRole("textbox"),
    ).toHaveValue("Water the plants.");
    await user.keyboard("{Escape}");
    await user.click(await button("Discard"));
    await gone("New schedule");
    expect(engine.calls).toEqual([]);
  });

  it("sends nothing when nothing was changed", async () => {
    engine.schedules = [
      answered({
        repeat: "weekly",
        at: "2020-01-01T09:00:30",
        paused: true,
      }),
    ];
    const { user } = openAt(`${PATH}/7/edit`);
    const form = within(await findPage("Edit schedule"));
    expect(
      form.getByRole("combobox", { name: "Day of the week" }),
    ).toHaveTextContent("Wednesday");
    await user.click(form.getByRole("button", { name: "Save" }));
    await findPage("Scheduled prompt");
    expect(engine.calls).toEqual([]);
  });

  it("refuses to overwrite a change made elsewhere, and keeps what was entered", async () => {
    const { user, rerender } = openAt(`${PATH}/7/edit`);
    const form = within(await findPage("Edit schedule"));
    fireEvent.change(form.getByLabelText("Time"), {
      target: { value: "10:30" },
    });
    // The other device's edit arrives before this one is saved.
    engine.schedules = [answered({ text: "Edited elsewhere.", revision: 4 })];
    rerender(<Settings events={[changed(5n)]} />);
    await waitFor(() => {
      expect(engine.reads).toBe(2);
    });
    expect(form.getByRole("textbox")).toHaveValue("Sum up the news.");

    engine.write = refusal(409, "conflict");
    await user.click(form.getByRole("button", { name: "Save" }));
    expect(await form.findByRole("alert")).toHaveTextContent(
      "The schedule was changed elsewhere.",
    );
    expect(form.getByLabelText("Time")).toHaveValue("10:30");
    expect(form.getByRole("textbox")).toHaveValue("Edited elsewhere.");

    engine.write = null;
    await user.click(form.getByRole("button", { name: "Save" }));
    await findPage("Scheduled prompt");
    const timing = { repeat: "daily", time: "10:30", zone: HERE };
    expect(engine.calls).toEqual([
      { op: "update", id: 7, revision: 3, timing },
      { op: "update", id: 7, revision: 4, timing },
    ]);
  });
});

describe("the schedules of a chat", () => {
  it("lists only those of the chat and leads to the page", async () => {
    engine.schedules = [
      answered({ session_id: 24, new_chat: true }),
      answered({ id: 8, text: "In another chat." }),
    ];
    const user = userEvent.setup();
    render(
      <ChatSchedules
        sessionId={24n}
        engine={{
          status: "online",
          error: null,
          deviceId: 1n,
          key: KEY,
          bots: BOTS,
          nodes: [],
          defaultBrowser: false,
          devices: [],
          events: [],
          tree: TREE,
          pair: vi.fn(),
          disconnect: vi.fn(),
          refresh: vi.fn(),
          send: vi.fn(),
          decide: vi.fn(),
          cancel: vi.fn(),
          grant: vi.fn(),
          revoke: vi.fn(),
          createBot: vi.fn(),
        }}
      />,
    );
    expect(await row("Sum up the news.")).toHaveTextContent(
      "Helper · New chat each time",
    );
    expect(screen.queryByText("In another chat.")).toBeNull();
    await user.click(await row("Sum up the news."));
    expect(window.location.pathname).toBe(`${PATH}/7`);
    await user.click(await button("All schedules"));
    expect(window.location.pathname).toBe(PATH);
  });
});
