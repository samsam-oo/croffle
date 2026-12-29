import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ChatTree, Engine, MessageHit, MessagePage } from "../connection";
import { RequestError } from "../connection/http";
import { highlight, MESSAGE_SEARCH_DELAY_MS } from "./messageSearch";
import { Roster } from "./Roster";

type SearchMessages = NonNullable<Engine["searchMessages"]>;
interface Asked {
  readonly resolve: (page: MessagePage) => void;
  readonly reject: (error: Error) => void;
}

const tree: ChatTree = {
  folders: [],
  chats: [
    { id: 30, title: "주간회의" },
    { id: 31, title: "Trip" },
  ].map((chat) => ({
    ...chat,
    botId: 1,
    members: [],
    folderId: null,
    pinned: false,
    archived: false,
    activity: chat.id,
  })),
};

function hit(cursor: number, extra: Partial<MessageHit> = {}): MessageHit {
  return {
    cursor: BigInt(cursor),
    sessionId: 31,
    botId: 1,
    role: "assistant",
    createdAtMs: 0,
    snippet: `회의 ${String(cursor)}`,
    ...extra,
  };
}

function page(
  hits: readonly MessageHit[],
  extra: Partial<MessagePage> = {},
): MessagePage {
  return { hits, next: null, partial: false, ...extra };
}

/** A search whose answers the test gives, in the order asked. */
function answers() {
  const asked: Asked[] = [];
  const search = vi.fn<SearchMessages>(
    () =>
      new Promise((resolve, reject) => {
        asked.push({ resolve, reject });
      }),
  );
  const settle = async (change: (answer: Asked) => void) => {
    const answer = asked.shift();
    if (answer === undefined) throw new Error("Nothing was asked.");
    await act(async () => {
      change(answer);
      await Promise.resolve();
    });
  };
  return {
    search,
    answer: (result: MessagePage) =>
      settle(({ resolve }) => {
        resolve(result);
      }),
    refuse: (status: number) =>
      settle(({ reject }) => {
        reject(new RequestError(status, "refused"));
      }),
  };
}

function show(searchMessages: SearchMessages, wide = true) {
  const onSelectMessage = vi.fn();
  const view = (status: Engine["status"]) => (
    <Roster
      engine={{
        status,
        error: null,
        deviceId: 3n,
        key: "",
        bots: [{ id: 1, name: "Scout", sessionId: 10n }],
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
        tree,
        changeTree: vi.fn(() => Promise.resolve(1)),
        searchMessages,
      }}
      tree={tree}
      selectedId={null}
      selectedRef={createRef<HTMLButtonElement>()}
      searchRef={createRef<HTMLInputElement>()}
      onSelect={vi.fn()}
      onSelectMessage={onSelectMessage}
      onNewChat={vi.fn()}
      onCreateBot={vi.fn()}
      {...(wide ? { navigationBar: null } : {})}
    />
  );
  const { rerender } = render(view("online"));
  return {
    onSelectMessage,
    connection: (status: Engine["status"]) => {
      rerender(view(status));
    },
  };
}

const field = () => screen.getByRole("searchbox", { name: "Search chats" });

function type(text: string) {
  if (document.activeElement !== field()) {
    act(() => {
      field().focus();
    });
  }
  fireEvent.change(field(), { target: { value: text } });
}

async function rest(ms = MESSAGE_SEARCH_DELAY_MS) {
  await act(() => vi.advanceTimersByTimeAsync(ms));
}

const press = (key: string) => fireEvent.keyDown(field(), { key });
const active = () => screen.getByRole("option", { selected: true });

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("highlight", () => {
  it.each([
    ["within a Korean word", "이번 주간회의는", ["회의"], ["회의"]],
    [
      "Hangul stored as separate jamo",
      "주간회의".normalize("NFD"),
      ["회의"],
      ["회의"],
    ],
    ["in any case", "Plan and PLAN", ["plan"], ["Plan", "PLAN"]],
    [
      "regex characters as they are",
      "a.c abc (x)*",
      ["a.c", "(x)*"],
      ["a.c", "(x)*"],
    ],
    ["words that overlap, once", "abcd", ["abc", "bcd"], ["abcd"]],
    [
      "after a letter that is longer in lowercase",
      "İİ plan",
      ["plan"],
      ["plan"],
    ],
  ])("marks %s", (_, text, words, expected) => {
    const pieces = highlight(text, words);
    expect(
      pieces.filter(({ match }) => match).map((piece) => piece.text),
    ).toEqual(expected);
    expect(pieces.map((piece) => piece.text).join("")).toBe(
      text.normalize("NFC"),
    );
  });
});

describe("in the wide panel", () => {
  it("asks once the query rests and drops the answer to an earlier one", async () => {
    const { search, answer } = answers();
    show(search);
    type("회");
    await rest();
    expect(search).not.toHaveBeenCalled();
    for (const text of ["회ㅇ", "회으", "회의"]) {
      type(text);
      await rest(MESSAGE_SEARCH_DELAY_MS - 1);
    }
    expect(search).not.toHaveBeenCalled();
    await rest(1);
    expect(search).toHaveBeenCalledOnce();
    expect(search.mock.calls[0]?.slice(0, 2)).toEqual(["회의", null]);

    type("회의 기록");
    expect(search.mock.calls[0]?.[2].aborted).toBe(true);
    await rest();
    await answer(page([hit(9, { snippet: "outdated 회의" })]));
    expect(screen.queryByText(/outdated/u)).toBeNull();
    await answer(page([hit(8, { snippet: "<b>회의</b> 기록" })]));
    const option = screen.getByRole("option");
    expect(option).toHaveTextContent("Trip, Scout: <b>회의</b> 기록");
    expect(
      Array.from(option.querySelectorAll("mark"), (mark) => mark.textContent),
    ).toEqual(["회의", "기록"]);
  });

  it("keeps the selection as messages arrive and walks both lists as one", async () => {
    const { search, answer } = answers();
    const { onSelectMessage } = show(search);
    type("회의");
    expect(active()).toHaveTextContent("주간회의");
    await rest();
    await answer(
      page([hit(9), hit(8, { sessionId: 99 }), hit(7, { role: "user" })]),
    );
    expect(active()).toHaveTextContent("주간회의");
    // The hit in a chat that is not in the list is left out.
    expect(screen.getAllByRole("option")).toHaveLength(3);
    press("ArrowDown");
    expect(active()).toHaveTextContent("Trip, Scout: 회의 9");
    press("ArrowDown");
    expect(active()).toHaveTextContent("Trip, You: 회의 7");
    press("ArrowDown");
    expect(active()).toHaveTextContent("주간회의");
    press("ArrowUp");
    press("Enter");
    expect(onSelectMessage).toHaveBeenCalledExactlyOnceWith(31, 7n);
    expect(screen.queryByRole("region", { name: "Chat search" })).toBeNull();
  });

  it("goes on from the first further message", async () => {
    const { search, answer } = answers();
    show(search);
    type("회의");
    await rest();
    await answer(page([hit(9), hit(8)], { next: 8n }));
    press("ArrowUp");
    expect(active()).toHaveAccessibleName("Show more messages");
    press("Enter");
    press("Enter");
    expect(search).toHaveBeenCalledTimes(2);
    expect(search.mock.calls[1]?.slice(0, 2)).toEqual(["회의", 8n]);
    expect(active()).toHaveAccessibleName("Show more messages");
    await answer(page([hit(5), hit(4)]));
    expect(active()).toHaveTextContent("회의 5");
    expect(screen.getAllByRole("option")).toHaveLength(5);
    expect(screen.queryByText("Show more messages")).toBeNull();
  });

  it("says nothing matches only once every message was searched", async () => {
    const { search, answer } = answers();
    show(search);
    type("nowhere");
    expect(screen.getByText("Searching messages…")).toBeVisible();
    await rest();
    await answer(page([], { next: 40n, partial: true }));
    expect(
      screen.getByText(/^Only newer messages were searched/u),
    ).toBeVisible();
    expect(screen.queryByText(/^No matching/u)).toBeNull();
    fireEvent.click(
      screen.getByRole("option", { name: "Search older messages" }),
    );
    expect(search.mock.calls[1]?.[1]).toBe(40n);
    await answer(page([]));
    expect(screen.getAllByText(/^No matching/u)).toHaveLength(1);
    expect(screen.getByText("No matching chats or messages")).toBeVisible();
  });

  it("offers a failed search again where it stopped", async () => {
    const { search, answer, refuse } = answers();
    show(search);
    type("회의");
    await rest();
    await answer(page([hit(9)], { next: 9n }));
    fireEvent.click(screen.getByRole("option", { name: "Show more messages" }));
    await refuse(503);
    expect(screen.getByText("Could not search messages.")).toBeVisible();
    expect(screen.getByText(/9/u)).toBeVisible();
    fireEvent.click(screen.getByRole("option", { name: "Search again" }));
    expect(search.mock.calls[2]?.[1]).toBe(9n);
    await answer(page([hit(3)]));
    expect(active()).toHaveTextContent("회의 3");
  });

  it("shows nothing for an older engine until the next connection", async () => {
    const { search, refuse } = answers();
    const { connection } = show(search);
    type("nowhere");
    await rest();
    await refuse(404);
    expect(screen.getByText("No matching chats")).toBeVisible();
    type("nowhere else");
    expect(screen.getByText("No matching chats")).toBeVisible();
    await rest();
    expect(search).toHaveBeenCalledOnce();

    connection("connecting");
    connection("online");
    await rest();
    expect(search).toHaveBeenCalledTimes(2);
  });

  it("searches no messages offline or among unread chats and recent places", async () => {
    const { search } = answers();
    const { connection } = show(search);
    type("회의");
    fireEvent.click(screen.getByRole("button", { name: "Recent places" }));
    await rest();
    fireEvent.click(screen.getByRole("button", { name: "Search filters" }));
    fireEvent.click(screen.getByRole("button", { name: "Unread" }));
    await rest();
    connection("connecting");
    fireEvent.click(screen.getByRole("button", { name: "All" }));
    await rest();
    expect(search).not.toHaveBeenCalled();
    expect(screen.queryByText(/^(?:Searching|No matching)/u)).toBeNull();
    connection("online");
    await rest();
    expect(search).toHaveBeenCalledOnce();
  });
});

describe("in the narrow list", () => {
  it("shows messages under the chats and moves through both with the arrow keys", async () => {
    const { search, answer } = answers();
    const { onSelectMessage } = show(search, false);
    type("회의");
    await rest();
    await answer(page([hit(9)], { next: 9n }));
    const row = within(
      screen.getByRole("list", { name: "Search results" }),
    ).getByRole("button", { name: /^Scout/u });
    act(() => {
      row.focus();
    });
    fireEvent.keyDown(row, { key: "ArrowDown" });
    const messages = within(screen.getByRole("region", { name: "Messages" }));
    const found = messages.getByRole("button", { name: /회의 9/u });
    expect(found).toHaveFocus();
    fireEvent.click(found);
    expect(onSelectMessage).toHaveBeenCalledExactlyOnceWith(31, 9n);

    const more = messages.getByRole("button", { name: "Show more messages" });
    act(() => {
      more.focus();
    });
    fireEvent.click(more);
    await answer(page([hit(6), hit(5)]));
    expect(messages.getByRole("button", { name: /회의 6/u })).toHaveFocus();
  });

  it("has one message when neither chats nor messages match", async () => {
    const { search, answer } = answers();
    show(search, false);
    type("nowhere");
    expect(screen.queryByText(/^No matching/u)).toBeNull();
    await rest();
    await answer(page([]));
    expect(screen.getAllByText(/^No matching/u)).toHaveLength(1);
  });
});
