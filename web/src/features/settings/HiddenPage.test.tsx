import { create } from "@bufbuild/protobuf";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent, ChatRoom, ChatTree } from "../connection";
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
    expect(path).toBe("/api/chat/hidden");
    if (typeof init.body === "string") {
      const body = JSON.parse(init.body) as { by_default: boolean };
      saved.push(body);
      hide = body.by_default;
    }
    return Promise.resolve(Response.json({ by_default: hide }));
  });
});

function page(changeTree = vi.fn(), events: readonly ChatEvent[] = []) {
  return (
    <HiddenPage
      engineKey="key"
      bots={BOTS}
      events={events}
      tree={TREE}
      changeTree={changeTree}
      online
    />
  );
}

it("lists hidden chats, also in an archived folder, to open or show again", async () => {
  const user = userEvent.setup();
  const changeTree = vi.fn().mockResolvedValue(22);
  render(page(changeTree));

  const list = within(screen.getByRole("list", { name: "Hidden" }));
  expect(list.getAllByRole("listitem").map((item) => item.textContent)).toEqual(
    ["Put away Chat · Research · In OldShow", "Nightly Chat · ResearchShow"],
  );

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
  expect(window.location.pathname).toBe("/chats/21");
});

it("keeps hidden chats off the archive and out of what a folder returns", () => {
  render(<ArchivePage bots={BOTS} tree={TREE} changeTree={undefined} online />);
  expect(
    screen.getAllByRole("listitem").map((item) => item.textContent),
  ).toEqual(["Old FolderRestore", "Done Chat · ResearchRestore"]);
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
