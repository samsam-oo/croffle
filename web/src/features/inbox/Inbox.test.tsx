import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createRef, useState } from "react";
import { describe, expect, it, vi } from "vitest";

import type { AskRequest, Question } from "../chat/asking/types";
import type { AskingView } from "../chat/asking/useAsking";
import type { Engine } from "../connection";
import type { SharedThread } from "../people/threads";
import type { PeopleApi } from "../people/types";
import { MobileNavigation } from "../shell/MobileNavigation";
import type { Item } from "./api";
import { ALL_ACTIVITY, Inbox, InboxButton } from "./Inbox";
import type { InboxState } from "./useInbox";

function item(
  kind: Item["kind"],
  title: string,
  changes: Partial<Item> = {},
): Item {
  const { count = 1, read = false } = changes;
  return {
    id: kind,
    kind,
    title,
    body: "",
    count,
    read,
    pending: false,
    at: Date.now(),
    session: "10",
    cursor: "20",
    room: null,
    target: null,
    sender: { kind: "bot", id: "1", name: "Scout" },
    chat: title,
    unread: read ? 0 : count,
    action: null,
    ...changes,
  };
}

function request(question: Question): AskRequest {
  return {
    request_id: "a".repeat(32),
    session_id: "10",
    bot_id: "1",
    turn: "20",
    expires_at_ms: Date.now() + 60_000,
    prompt: { title: "Release", questions: [question] },
  };
}

function inboxState(items: Item[]): InboxState {
  return {
    items,
    loading: false,
    error: false,
    markRead: vi.fn(),
    resolve: vi.fn(),
    refresh: vi.fn(),
  };
}

type Shown = Omit<Partial<Parameters<typeof Inbox>[0]>, "state">;

/** The list with a view of its own, as the workspace keeps it. */
function List(props: Omit<Parameters<typeof Inbox>[0], "view" | "onView">) {
  const [view, setView] = useState(ALL_ACTIVITY);
  return <Inbox {...props} view={view} onView={setView} />;
}

function show(
  items: Item[],
  requests: AskRequest[] = [],
  bots: Engine["bots"] = [],
  shown: Shown = {},
  tree?: Engine["tree"],
) {
  const engine: Engine = {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "device-key",
    bots,
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events: [],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(),
    decide: vi.fn(),
    cancel: vi.fn(),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
    ...(tree && { tree }),
  };
  const asking: AskingView = {
    requests,
    missed: new Set(),
    cards: [],
    settled: true,
    reload: vi.fn(),
    submit: vi.fn().mockResolvedValue(undefined),
  };
  const state = inboxState(items);
  const user = userEvent.setup();
  const onOpen = vi.fn();
  const listRef = createRef<HTMLElement>();
  const placeRef = { current: 0 };
  const view = (current: InboxState, changes: Shown = shown) => (
    <>
      <InboxButton
        active={false}
        state={current}
        onOpen={vi.fn()}
        onClose={vi.fn()}
      />
      <List
        state={current}
        engine={engine}
        asking={asking}
        people={null}
        threads={[]}
        listRef={listRef}
        placeRef={placeRef}
        onOpen={onOpen}
        {...changes}
      />
    </>
  );
  const { rerender, unmount } = render(view(state));
  return {
    unmount,
    state,
    engine,
    submit: vi.mocked(asking.submit),
    user,
    onOpen,
    update: (changes: Partial<InboxState>, next?: Shown) => {
      rerender(view({ ...state, ...changes }, next));
    },
    click: (name: string | RegExp) =>
      user.click(screen.getByRole("button", { name })),
  };
}

const section = (name: string) => within(screen.getByRole("list", { name }));
const bell = () => screen.getByRole("button", { name: "Open Inbox" });

describe.each(["wide", "mobile"])("%s Inbox bell", (layout) => {
  it.each([
    [0, 0, null, "0 unread"],
    [1, 0, "1", "1 unread"],
    [98, 0, "98", "98 unread"],
    [99, 0, "99+", "99 unread"],
    [123, 0, "99+", "123 unread"],
    [5, 2, "2", "2 pending, 5 unread"],
    [1, 99, "99+", "99 pending, 1 unread"],
    [1, 123, "99+", "123 pending, 1 unread"],
  ] as const)(
    "shows the badge for %i unread and %i pending",
    (unread, pending, badge, description) => {
      const state = inboxState([
        item("reply", "Earlier", { read: true }),
        ...Array.from({ length: unread }, (_, i) =>
          item("reply", "Plans", { id: `reply-${String(i)}`, count: 12 }),
        ),
        ...Array.from({ length: pending }, (_, i) =>
          item("approval", "Photos", {
            id: `approval-${String(i)}`,
            pending: true,
            read: true,
          }),
        ),
      ]);
      render(
        <MobileNavigation value={layout === "mobile"}>
          <InboxButton
            active={false}
            state={state}
            onOpen={vi.fn()}
            onClose={vi.fn()}
          />
        </MobileNavigation>,
      );

      const button = bell();
      expect(button).toHaveAccessibleDescription(description);
      // A number in the button would have to be part of its name.
      expect(button).toHaveTextContent(/^$/u);
      const indicator = screen.queryByText(/^\d+\+?$/);
      if (badge === null) {
        expect(indicator).not.toBeInTheDocument();
      } else {
        expect(indicator).toBeVisible();
        expect(indicator?.textContent).toBe(badge);
      }
    },
  );
});

describe("personal Inbox", () => {
  const bots = [{ id: 1, name: "Scout", sessionId: 10n }];
  const batch = {
    bot_id: 1,
    ideas: ["Plan a trip."],
    expires_at_ms: Date.now() + 3_600_000,
  };

  it("shows ideas between pending work and recent activity only in unfiltered All", async () => {
    vi.stubGlobal("fetch", () =>
      Promise.resolve(Response.json({ bots: [batch] })),
    );
    const { click, state } = show(
      [
        item("approval", "Photos", { pending: true, read: true }),
        item("reply", "Plans", { at: 1 }),
      ],
      [],
      bots,
    );
    await screen.findByRole("button", { name: /Review 1 idea/ });
    expect(
      screen
        .getAllByRole("heading", { level: 3 })
        .map((heading) => heading.textContent),
    ).toEqual(["Needs attention", "Ideas", "Recent"]);
    expect(bell()).toHaveAccessibleDescription("1 pending, 1 unread");
    for (const filter of [/^Needs attention/, "Replies", "Requests"]) {
      await click(filter);
      expect(screen.queryByText("Ideas")).toBeNull();
      expect(screen.queryByText(/Plan a trip/)).toBeNull();
    }
    await click("All");
    await screen.findByText(/Plan a trip/);
    await click("Unread only");
    expect(screen.queryByText("Ideas")).toBeNull();
    expect(screen.queryByText(/Plan a trip/)).toBeNull();
    expect(state.markRead).not.toHaveBeenCalled();
    expect(state.resolve).not.toHaveBeenCalled();
  });

  it("shows an idea instead of the empty state and refreshes it on reopening", async () => {
    let available = true;
    vi.stubGlobal("fetch", () =>
      Promise.resolve(Response.json({ bots: available ? [batch] : [] })),
    );
    const { unmount, click } = show([], [], bots);
    expect(await screen.findByText(/Plan a trip/)).toBeVisible();
    expect(screen.queryByText("No activity yet")).toBeNull();
    expect(bell()).toHaveAccessibleDescription("0 unread");
    expect(
      screen.getByRole("button", { name: "Mark all read" }),
    ).toBeDisabled();
    await click("Unread only");
    expect(screen.getByText("No unread items")).toBeVisible();
    await click("Show all activity");
    expect(await screen.findByText(/Plan a trip/)).toBeVisible();
    unmount();
    available = false;
    show([], [], bots);
    expect(await screen.findByText("No activity yet")).toBeVisible();
    expect(screen.queryByText("Ideas")).toBeNull();
    expect(screen.queryByText(/Plan a trip/)).toBeNull();
  });

  it("keeps read work ahead of newer replies and counts only unresolved items on the bell", async () => {
    const replies = item("reply", "Plans", { count: 12 });
    const failure = item("failure", "Import", { pending: true, at: 1 });
    const approval = item("approval", "Photos", { pending: true, read: true });
    const items = [replies, approval, failure];
    const { click, state, update } = show(items);
    expect(bell()).toHaveAccessibleDescription("2 pending, 2 unread");
    expect(screen.getByText("2", { selector: "[aria-hidden]" })).toBeVisible();
    expect(screen.getAllByRole("list")[0]).toHaveAccessibleName(
      "Needs attention",
    );
    expect(section("Needs attention").getByText("Photos")).toBeVisible();
    expect(
      screen.getByRole("button", { name: /^12 unread\. Scout Plans/u }),
    ).toHaveTextContent("12");
    expect(state.markRead).not.toHaveBeenCalled();

    await click("Replies");
    expect(screen.queryByText("Import")).not.toBeInTheDocument();
    await click("Mark all read");
    expect(state.markRead).toHaveBeenCalledExactlyOnceWith([
      replies.id,
      failure.id,
    ]);
    expect(state.resolve).not.toHaveBeenCalled();
    update({ items: items.map((row) => ({ ...row, read: true, unread: 0 })) });
    expect(bell()).toHaveAccessibleDescription("2 pending, 0 unread");
    await click(/^Needs attention/);
    expect(screen.getByText("Photos")).toBeVisible();
    await click("Mark resolved");
    expect(state.resolve).toHaveBeenCalledExactlyOnceWith(failure.id);
  });

  it("combines Unread only with each source filter without suppressing read history", async () => {
    const mention = item("mention", "Standup");
    const scheduled = item("scheduled", "Digest", { read: true });
    const offer = item("offer", "Library", { pending: true });
    const approval = item("approval", "Reports", { read: true });
    const { click, user, update } = show([mention, scheduled, offer, approval]);
    await click("Replies");
    expect(screen.getByText("Standup")).toBeVisible();
    expect(screen.getByText("Digest")).toBeVisible();
    expect(screen.queryByText("Library")).not.toBeInTheDocument();
    const unread = screen.getByRole("button", { name: "Unread only" });
    await user.click(unread);
    expect(screen.queryByText("Digest")).not.toBeInTheDocument();
    await user.tab();
    expect(screen.getByRole("button", { name: "Mark all read" })).toHaveFocus();
    await user.tab();
    expect(screen.getByRole("button", { name: "All" })).toHaveFocus();
    await click("Requests");
    expect(unread).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("Library")).toBeVisible();
    expect(screen.queryByText("Standup")).not.toBeInTheDocument();
    expect(screen.queryByText("Reports")).not.toBeInTheDocument();
    update({ items: [mention, scheduled, approval] });
    expect(screen.getByText("No unread items")).toBeVisible();
    expect(bell()).toHaveAccessibleDescription("1 unread");
    await click("Show all activity");
    expect(unread).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByText("Reports")).toBeVisible();
  });

  it("gives mobile feedback only when a filter changes, including a single reset", async () => {
    const vibrate = vi.fn();
    vi.stubGlobal("navigator", { maxTouchPoints: 1, vibrate });
    const { click } = show([item("reply", "Done", { read: true })]);
    await click("All");
    expect(vibrate).not.toHaveBeenCalled();
    await click("Replies");
    await click("Replies");
    expect(vibrate).toHaveBeenCalledOnce();
    await click("Unread only");
    expect(vibrate).toHaveBeenCalledTimes(2);
    await click("Show all activity");
    expect(vibrate).toHaveBeenCalledTimes(3);
    expect(screen.getByText("Done")).toBeVisible();
  });

  it("groups by the local day rather than rolling 24-hour windows", () => {
    vi.useFakeTimers({ now: new Date(2026, 0, 1, 0, 1) });
    try {
      show([
        item("reply", "Now"),
        item("scheduled", "Two minutes ago", {
          at: new Date(2025, 11, 31, 23, 59).getTime(),
        }),
        item("mention", "Earlier", {
          at: new Date(2025, 11, 30, 23, 59).getTime(),
        }),
      ]);
      expect(section("Today").getByText("Now")).toBeVisible();
      expect(section("Yesterday").getByText("Two minutes ago")).toBeVisible();
      expect(section("Recent").getByText("Earlier")).toBeVisible();
    } finally {
      vi.useRealTimers();
    }
  });

  it("answers the specific open question, not a newer one or its chat, and refreshes", async () => {
    const current = request({
      id: "site",
      type: "single_select",
      title: "Where?",
      options: [
        { id: "prod", label: "Production" },
        { id: "test", label: "Staging" },
      ],
    });
    const target = current.request_id;
    const { click, submit, state, engine, onOpen } = show(
      [item("question", "Build", { target, pending: true })],
      [{ ...current, request_id: "b".repeat(32) }, current],
    );
    expect(screen.getByText("Release · Where?")).toBeVisible();
    await click("Staging");
    expect(submit).toHaveBeenCalledExactlyOnceWith({
      request_id: target,
      status: "answered",
      answers: { site: { state: "answered", option: "test" } },
    });
    expect(engine.send).not.toHaveBeenCalled();
    expect(onOpen).not.toHaveBeenCalled();
    expect(state.refresh).toHaveBeenCalledOnce();
  });

  it.each(["text", "textarea"] as const)(
    "sends an exact multiline %s answer only from the arrow",
    async (type) => {
      const ask = request({ id: "notes", type, title: "Notes?" });
      const { user, click, submit, state, engine, onOpen } = show(
        [
          item("question", "Build", {
            target: ask.request_id,
            pending: true,
          }),
        ],
        [ask],
      );
      const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
        name: "Notes?",
      });
      await user.type(
        field,
        " first{Enter}다음{Shift>}{Enter}{/Shift}👍 {Enter}",
      );
      expect(field).toHaveValue(" first\n다음\n👍 \n");
      expect(screen.getByText("Enter for a new line")).toBeVisible();
      const form = field.form;
      if (form === null) throw new Error("The question has no form.");
      fireEvent.submit(form);
      expect(submit).not.toHaveBeenCalled();
      expect(state.markRead).not.toHaveBeenCalled();
      expect(state.refresh).not.toHaveBeenCalled();
      await click("Send answer");
      expect(submit).toHaveBeenCalledExactlyOnceWith({
        request_id: ask.request_id,
        status: "answered",
        answers: {
          notes: { state: "answered", value: " first\n다음\n👍 \n" },
        },
      });
      expect(state.markRead).toHaveBeenCalledExactlyOnceWith(["question"]);
      expect(state.refresh).toHaveBeenCalledOnce();
      expect(engine.send).not.toHaveBeenCalled();
      expect(onOpen).not.toHaveBeenCalled();
    },
  );

  it.each(["text", "textarea"] as const)(
    "keeps IME confirmation and virtual Enter native in an inline %s answer",
    async (type) => {
      const ask = request({ id: "notes", type, title: "Notes?" });
      const { click, submit } = show(
        [
          item("question", "Build", {
            target: ask.request_id,
            pending: true,
          }),
        ],
        [ask],
      );
      const field = screen.getByRole("textbox", { name: "Notes?" });
      fireEvent.compositionStart(field);
      fireEvent.change(field, { target: { value: "한" } });
      expect(
        fireEvent.keyDown(field, {
          key: "Enter",
          code: "Enter",
          isComposing: true,
        }),
      ).toBe(true);
      fireEvent.compositionEnd(field, { data: "한" });
      for (const key of [
        { code: "Enter" },
        { code: "Enter", keyCode: 229 },
        { code: "", keyCode: 13 },
        { code: "NumpadEnter" },
      ]) {
        expect(fireEvent.keyDown(field, { key: "Enter", ...key })).toBe(true);
      }
      fireEvent.change(field, { target: { value: " 한\n\n다음 👍\n" } });
      expect(submit).not.toHaveBeenCalled();
      expect(field).toHaveValue(" 한\n\n다음 👍\n");
      await click("Send answer");
      expect(submit).toHaveBeenCalledExactlyOnceWith({
        request_id: ask.request_id,
        status: "answered",
        answers: { notes: { state: "answered", value: " 한\n\n다음 👍\n" } },
      });
    },
  );

  it("names bots in an inline answer without sending it, and shows a chat by its title", async () => {
    const ask = request({ id: "notes", type: "text", title: "Notes?" });
    const { user, submit } = show(
      [
        item("question", "Build", { target: ask.request_id, pending: true }),
        item("reply", "Trip", { body: "As in #[42:주말 여행]" }),
      ],
      [ask],
      [
        { id: 1, name: "Scout", sessionId: 1n },
        { id: 2, name: "Ada", sessionId: 2n },
      ],
    );
    expect(screen.getByText("As in #주말 여행")).toBeVisible();
    const field = screen.getByRole("textbox", { name: "Notes?" });
    await user.type(field, "Ask @ad{Enter}");
    expect(field).toHaveValue("Ask @Ada ");
    expect(submit).not.toHaveBeenCalled();
  });

  it("preserves a refused text answer but never carries it to a replacement question", async () => {
    const ask = request({ id: "notes", type: "text", title: "Notes?" });
    const question = item("question", "Build", {
      target: ask.request_id,
      pending: true,
    });
    const { user, click, submit, update } = show([question], [ask]);
    submit.mockRejectedValueOnce(new Error("Could not send your answer."));
    const input = screen.getByRole("textbox", { name: "Notes?" });
    await user.type(input, "keep this note");
    await click("Send answer");
    expect(screen.getByRole("alert")).toHaveTextContent("Could not send");
    expect(input).toHaveValue("keep this note");
    update({ items: [{ ...question, target: "c".repeat(32) }] });
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(submit).toHaveBeenCalledOnce();
  });

  it("keeps the last snapshot on a refresh error without presenting it as current", async () => {
    const { state, click, update } = show([item("reply", "Report")]);
    update({ error: true });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not update Inbox",
    );
    expect(screen.getByText("Report")).toBeVisible();
    await click("Try again");
    expect(state.refresh).toHaveBeenCalledOnce();
    update({ items: [] });
    expect(screen.getByText("No activity yet")).toBeVisible();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not offer an answer for a different chat with the same request id", () => {
    const ask = request({ id: "next", title: "Continue?", type: "boolean" });
    show(
      [
        item("question", "Plans", {
          target: ask.request_id,
          pending: true,
          session: "11",
        }),
      ],
      [ask],
    );
    expect(screen.getByText("Plans")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Yes" }),
    ).not.toBeInTheDocument();
  });

  it("leaves a choice about the screen or a step in the browser to its card", () => {
    const step = {
      id: "step",
      type: "single_select",
      title: "Ready?",
      options: [
        { id: "done", label: "Done" },
        { id: "skip", label: "Skip" },
      ],
    } as const;
    const asks = [
      request(step),
      { ...request({ ...step, screen: true }), request_id: "b".repeat(32) },
      {
        ...request({ ...step, take_control: true }),
        request_id: "c".repeat(32),
      },
    ];
    show(
      asks.map(({ request_id: target }) =>
        item("question", "Build", { target, pending: true }),
      ),
      asks,
    );
    // Only the plain one.
    expect(screen.getAllByRole("button", { name: "Done" })).toHaveLength(1);
  });

  it("opens approvals and questions needing context for review without inline decisions", async () => {
    const ask = request({
      id: "continue",
      type: "boolean",
      title: "Continue?",
      reason: "Read the file first",
    });
    const target = ask.request_id;
    const approval = item("approval", "Channel", {
      pending: true,
      session: "0",
      target: "9",
      sender: null,
      chat: null,
    });
    const question = item("question", "Review", { pending: true, target });
    // Simple enough to answer here, but of a hidden chat.
    const simple = request({ id: "ship", type: "boolean", title: "Ship it?" });
    const hidden = {
      ...simple,
      request_id: "b".repeat(32),
      session_id: "0",
    };
    const channel = item("question", "Elsewhere", {
      id: "question-channel",
      pending: true,
      session: "0",
      target: hidden.request_id,
      sender: null,
      chat: null,
    });
    const { click, engine, submit, onOpen } = show(
      [approval, question, channel],
      [ask, hidden],
    );
    expect(screen.queryByText("Ship it?")).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Yes" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
    await click(/Approval\.\s*Channel/);
    expect(onOpen).toHaveBeenCalledWith(approval);
    await click(/Question\.\s*Scout/);
    expect(onOpen).toHaveBeenCalledWith(question);
    await click(/Question\.\s*Elsewhere/);
    expect(onOpen).toHaveBeenCalledWith(channel);
    expect(engine.decide).not.toHaveBeenCalled();
    expect(submit).not.toHaveBeenCalled();
  });

  it("goes by who wrote and where, leaving out a chat without a name of its own", () => {
    const sent = (id: string, changes: Partial<Item>) =>
      item("reply", "Old title", { id, read: true, ...changes });
    const room = { session: null, cursor: null, room: "c".repeat(32) };
    show(
      [
        sent("1", { chat: "General", body: "From a renamed bot" }),
        sent("2", {
          ...room,
          chat: "General",
          sender: { kind: "person", id: "a".repeat(32), name: "Jo" },
        }),
        sent("3", { sender: null, chat: null }),
        sent("4", {
          kind: "vault",
          title: "A bot used a secure form",
          body: "Sent to the browser.",
          session: null,
          sender: null,
          chat: null,
        }),
      ],
      [],
      [{ id: 1, name: "Ranger", sessionId: 10n }],
    );
    const names = section("Today")
      .getAllByRole("button")
      .map((row) => row.textContent.replace(/\s+/gu, " ").trim());
    expect(names[0]).toMatch(/^Ranger \d.*From a renamed bot$/u);
    expect(names[0]).not.toContain("General");
    expect(names[1]).toMatch(/^J Jo General/u);
    // An older engine names nobody but in the title.
    expect(names[2]).toMatch(/^Old title/u);
    expect(names[3]).toMatch(/^Vault.*A bot used a secure form$/u);
  });

  it("puts the title first in a one-to-one chat, as the chat list does, and who wrote in a group", () => {
    const chat = (id: number, title: string, members: number[] = []) => ({
      id,
      botId: 1,
      members,
      title,
      folderId: null,
      pinned: false,
      archived: false,
      activity: 1,
    });
    const thread = (
      id: string,
      title: string,
      changes: Partial<SharedThread> = {},
    ): SharedThread => ({
      id,
      title,
      avatar: "",
      peers: [{ id: "a".repeat(32), name: "Kai", avatar: "" }],
      bots: [],
      oneToOne: true,
      summary: "",
      search: "",
      pending: false,
      unread: 0,
      ...changes,
    });
    const reply = (id: string, title: string) =>
      item("reply", title, { id, session: id, read: true });
    const post = (room: string, title: string, sender = "Kai") =>
      item("reply", title, {
        id: `room:${room}`,
        room,
        session: null,
        cursor: null,
        read: true,
        sender: { kind: "person", id: "a".repeat(32), name: sender },
      });
    const [trip, plain, helped, party] = ["1", "2", "3", "4"].map((id) =>
      id.repeat(32),
    ) as [string, string, string, string];
    show(
      [
        reply("10", "Plans"),
        reply("11", "General"),
        reply("12", "Standup"),
        post(trip, "Trip"),
        post(plain, "Jo, Kai"),
        post(helped, "Jo, Kai"),
        post(party, "Jo, Kai, Ben"),
      ],
      [],
      [{ id: 1, name: "Scout", sessionId: 11n }],
      {
        threads: [
          thread(trip, "Trip", { aside: "Kai" }),
          thread(plain, "Kai"),
          thread(helped, "Kai · Echo", { bots: ["Echo"] }),
          thread(party, "Jo, Kai, Ben", { oneToOne: false }),
        ],
      },
      {
        chats: [
          chat(10, "Plans"),
          chat(11, "General"),
          chat(12, "Standup", [1, 2]),
        ],
        folders: [],
      },
    );
    expect(
      section("Today")
        .getAllByRole("button")
        .map((row) =>
          Array.from(row.querySelectorAll("bdi"), (part) => part.textContent)
            // The last is the text of the message.
            .slice(0, -1)
            .join(", "),
        ),
    ).toEqual([
      "Plans, Scout",
      "Scout",
      "Scout, Standup",
      "Trip, Kai",
      "Kai",
      "Kai · Echo, Kai",
      "Kai, Jo, Kai, Ben",
    ]);
  });

  it("decides only on the whole action shown, once, and again after a reconnect", async () => {
    const action = `/run printf '${"x".repeat(1900)}'`;
    const approval = item("approval", "Photos", {
      pending: true,
      target: "9",
      body: "Review the approval request.",
      action,
    });
    const { click, engine, state, update } = show([approval]);
    expect(
      screen.getByRole("region", { name: "Exact request" }),
    ).toHaveTextContent(action.slice("/run ".length));
    await click("Approve");
    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(9n, true);
    expect(state.markRead).toHaveBeenCalledExactlyOnceWith([approval.id]);
    expect(screen.getByRole("button", { name: "Deny" })).toBeDisabled();
    // The first decision wins, also one of another device.
    update({}, { engine: { ...engine, status: "connecting" } });
    update({}, { engine });
    expect(screen.getByRole("button", { name: "Deny" })).toBeEnabled();
    update({ items: [{ ...approval, pending: false, action: null }] });
    expect(screen.queryByRole("button", { name: "Deny" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Exact request" })).toBeNull();
  });

  it("leaves an action it was not told, and a change of croffle itself, to the chat", () => {
    show([
      item("approval", "Long", {
        id: "long",
        pending: true,
        target: "8",
        body: "Review the approval request.",
      }),
      item("approval", "Setup", {
        id: "setup",
        pending: true,
        target: "9",
        action: "/manage create_bot",
      }),
    ]);
    expect(screen.getByText("Review the approval request.")).toBeVisible();
    expect(screen.getByText("Create a bot")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Deny" })).toBeNull();
  });

  it("answers a friend request as Friends does and says why it could not", async () => {
    const user = "a".repeat(32);
    const social = vi
      .fn<PeopleApi["social"]>()
      .mockImplementationOnce((_action, report) => {
        report?.("Could not save.");
        return Promise.reject(new Error("offline"));
      })
      .mockResolvedValueOnce(undefined);
    const people: PeopleApi = {
      accounts: {
        me: {
          id: "b".repeat(32),
          name: "Me",
          username: "me",
          avatar: "",
          status: "",
          role: "owner",
          suspended: false,
        },
        members: [],
        can_invite: false,
      },
      contacts: [],
      busy: false,
      account: vi.fn(),
      roster: vi.fn(),
      social,
    };
    const { click, state } = show(
      [
        item("friend", "Jo", {
          pending: true,
          session: null,
          cursor: null,
          target: user,
          sender: { kind: "person", id: user, name: "Jo" },
          chat: null,
        }),
      ],
      [],
      [],
      { people },
    );
    await click("Accept");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not save.",
    );
    await click("Decline");
    expect(social.mock.calls.map(([action]) => action)).toEqual([
      { op: "accept", user },
      { op: "reject", user },
    ]);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(state.refresh).toHaveBeenCalledTimes(2);
  });

  it("offers what a row can do on a right click and on Shift+F10", async () => {
    const reply = item("reply", "Plans");
    const failure = item("failure", "Import", { pending: true });
    const { state, user, onOpen } = show([reply, failure]);
    const labels = () =>
      screen.getAllByRole("menuitem").map((entry) => entry.textContent);

    await user.pointer({
      keys: "[MouseRight]",
      target: screen.getByRole("button", { name: /Plans/u }),
    });
    expect(labels()).toEqual(["Open", "Mark as read"]);
    await user.click(screen.getByRole("menuitem", { name: "Mark as read" }));
    expect(state.markRead).toHaveBeenCalledExactlyOnceWith([reply.id]);
    expect(onOpen).not.toHaveBeenCalled();

    screen.getByRole("button", { name: /Import/u }).focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(labels()).toEqual(["Open", "Mark as read", "Mark resolved"]);
    await user.click(screen.getByRole("menuitem", { name: "Mark resolved" }));
    expect(state.resolve).toHaveBeenCalledExactlyOnceWith(failure.id);
  });

  it("folds only the answers that the open chat has as well", () => {
    const ask = request({ id: "next", title: "Continue?", type: "boolean" });
    const question = item("question", "Build", {
      id: "question",
      pending: true,
      target: ask.request_id,
    });
    const items = [
      question,
      item("failure", "Import", { id: "failure", pending: true }),
      item("approval", "Photos", {
        id: "approval",
        pending: true,
        session: "11",
        target: "9",
        action: "/run date",
      }),
    ];
    show(items, [ask], [], { chosen: question, openChat: "10" });
    expect(screen.getByRole("button", { name: /Question/u })).toHaveAttribute(
      "aria-current",
      "true",
    );
    expect(screen.queryByRole("button", { name: "Yes" })).toBeNull();
    expect(screen.getByRole("button", { name: "Mark resolved" })).toBeVisible();
    expect(screen.getByRole("button", { name: "Approve" })).toBeVisible();
  });
});
