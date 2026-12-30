import { create } from "@bufbuild/protobuf";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent, ChatRoom, ChatTree, Engine } from "../connection";
import { ArchivePage } from "./ArchivePage";
import { HiddenPage } from "./HiddenPage";

const BOTS = [{ id: 1, name: "Research", sessionId: 10n }];

function chat(id: number, title: string, extra: Partial<ChatRoom>): ChatRoom {
  return {
    id,
    botId: 1,
    members: [],
    title,
    folderId: null,
    pinned: false,
    archived: false,
    activity: id,
    ...extra,
  };
}

const TREE: ChatTree = {
  folders: [{ id: 5, title: "Old", archived: true }],
  chats: [
    chat(20, "Plans", {}),
    chat(21, "Nightly", { hidden: true }),
    chat(22, "Put away", { hidden: true, folderId: 5 }),
    chat(23, "Done", { archived: true }),
  ],
};

/** The engine's choice, which another device can change too. */
let hide = false;
const saved: unknown[] = [];

beforeEach(() => {
  hide = false;
  saved.length = 0;
  window.history.replaceState(null, "", "/settings/hidden-chats");
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (path === "/api/chat/archived") {
      return Promise.resolve(Response.json({ chats: [], next: null }));
    }
    expect(path).toBe("/api/chat/hidden");
    if (typeof init.body === "string") {
      const body = JSON.parse(init.body) as { by_default: boolean };
      saved.push(body);
      hide = body.by_default;
    }
    return Promise.resolve(Response.json({ by_default: hide }));
  });
});

function page(
  changeTree = vi.fn(),
  events: readonly ChatEvent[] = [],
  searchMessages?: Engine["searchMessages"],
) {
  return (
    <HiddenPage
      engineKey="key"
      bots={BOTS}
      events={events}
      tree={TREE}
      changeTree={changeTree}
      searchMessages={searchMessages}
      online
    />
  );
}

it("lists hidden chats, also in an archived folder, to open or show again", async () => {
  const user = userEvent.setup();
  const changeTree = vi.fn().mockResolvedValue(22);
  render(page(changeTree));

  const list = within(screen.getByRole("list", { name: "Hidden" }));
  expect(list.getAllByRole("listitem")).toHaveLength(2);
  expect(list.getByText("Put away")).toBeInTheDocument();
  expect(list.getByText("Nightly")).toBeInTheDocument();
  expect(list.queryByText("Plans")).not.toBeInTheDocument();
  expect(list.queryByText("Done")).not.toBeInTheDocument();

  await user.click(list.getByRole("button", { name: /^Put away/u }));
  await user.click(
    list.getByRole("button", { name: "Show Put away in chat list" }),
  );
  expect(changeTree).toHaveBeenCalledExactlyOnceWith({
    op: "hide",
    id: 22,
    hidden: false,
  });
  expect(
    await screen.findByText("Put away is in the chat list again."),
  ).toBeInTheDocument();

  await user.click(list.getByRole("button", { name: /^Nightly/u }));
  const nightlyRow = list.getByText("Nightly").closest("li");
  if (nightlyRow === null) throw new Error("Missing hidden chat row");
  const nightly = within(nightlyRow);
  await user.click(nightly.getByRole("button", { name: "Open chat" }));
  expect(window.location.pathname).toBe("/chats/21");
});

it("keeps hidden chats off the archive and out of what a folder returns", async () => {
  render(
    <ArchivePage
      engineKey="key"
      bots={BOTS}
      tree={TREE}
      changeTree={undefined}
      online
    />,
  );
  expect(
    screen.getByRole("button", { name: "Details: Old" }),
  ).toBeInTheDocument();
  expect(
    await screen.findByRole("button", { name: "Details: Done" }),
  ).toBeInTheDocument();
  expect(screen.queryByText("Nightly")).not.toBeInTheDocument();
  expect(screen.queryByText("Put away")).not.toBeInTheDocument();
});

it("searches hidden titles and bots, then includes only hidden message hits", async () => {
  const user = userEvent.setup();
  const searchMessages = vi
    .fn<NonNullable<Engine["searchMessages"]>>()
    .mockResolvedValue({
      hits: [
        {
          cursor: 5n,
          sessionId: 20,
          botId: 1,
          role: "assistant",
          createdAtMs: 0,
          snippet: "Visible conversation result",
        },
        {
          cursor: 6n,
          sessionId: 21,
          botId: 1,
          role: "assistant",
          createdAtMs: 0,
          snippet: "A matching deployment message",
        },
      ],
      next: null,
      partial: false,
    });
  render(page(undefined, [], searchMessages));
  const input = screen.getByRole("searchbox", {
    name: "Search titles, bots and messages",
  });
  await user.type(input, "Put");
  expect(screen.getByText("Put away")).toBeInTheDocument();
  expect(screen.queryByText("Nightly")).not.toBeInTheDocument();
  await user.clear(input);
  await user.type(input, "Research");
  expect(screen.getByText("Put away")).toBeInTheDocument();
  expect(screen.getByText("Nightly")).toBeInTheDocument();
  await user.clear(input);
  await user.type(input, "deployment");
  expect(
    await screen.findByText("A matching deployment message"),
  ).toBeInTheDocument();
  expect(searchMessages).toHaveBeenLastCalledWith(
    "deployment",
    null,
    expect.any(AbortSignal),
  );
  expect(screen.getByText("Nightly")).toBeInTheDocument();
  expect(screen.queryByText("Put away")).not.toBeInTheDocument();
  expect(
    screen.queryByText("Visible conversation result"),
  ).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: /^Nightly/u }));
  await user.click(screen.getByRole("button", { name: "Open chat" }));
  expect(window.location.pathname).toBe("/chats/21/messages/6");
});

it("saves the choice for apps and bots and follows another device", async () => {
  const user = userEvent.setup();
  const { rerender } = render(page());
  const choice = screen.getByRole("switch", {
    name: "Hide chats of apps and bots",
  });
  await waitFor(() => {
    expect(choice).toBeEnabled();
  });
  expect(choice).not.toBeChecked();
  await user.click(choice);
  await waitFor(() => {
    expect(choice).toBeChecked();
  });
  expect(saved).toEqual([{ by_default: true }]);

  hide = false;
  const changed = create(EventSchema, {
    cursor: 9n,
    kind: "settings_changed",
    text: "chats.hidden",
  });
  rerender(page(undefined, [changed]));
  await waitFor(() => {
    expect(choice).not.toBeChecked();
  });
});
