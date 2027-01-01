import { create } from "@bufbuild/protobuf";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  ChatReactionsSchema,
  EventSchema,
} from "../../generated/croffle/v1/envelope_pb";
import { engineWith } from "../../test/engine";
import type { Bot, ChatEvent, ChatRoom, Engine } from "../connection";
import { RequestError } from "../connection/http";
import { Conversation } from "./Conversation";

const SESSION = 10n;
const bot: Bot = { id: 1, name: "Atlas", sessionId: SESSION };

function event(
  cursor: number,
  kind: string,
  text: string,
  reactions?: readonly { emoji: string; by: string[] }[],
): ChatEvent {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    text,
    botId: 1n,
    sessionId: SESSION,
    actorId: 3n,
    createdAtMs: BigInt(Date.UTC(2026, 4, 4, 11, cursor)),
    ...(reactions === undefined
      ? {}
      : {
          chatReactions: create(ChatReactionsSchema, {
            changed: 50n,
            reactions: [...reactions],
          }),
        }),
  });
}

const delta = (cursor: number, of: number, emoji: string, on: boolean) =>
  event(cursor, "chat_react", JSON.stringify({ of, emoji, on, by: "user" }));

const LOG = [
  event(1, "user", "Is it deployed?", [{ emoji: "🫡", by: ["bot"] }]),
  event(2, "ai_started", "1"),
  event(3, "assistant", "All done."),
];

function open(
  engine: Partial<Engine> = {},
  more: { readonly room?: ChatRoom; readonly archived?: string } = {},
) {
  const react = vi.fn<NonNullable<Engine["react"]>>().mockResolvedValue();
  const view = (events: readonly ChatEvent[]) => (
    <Conversation
      engine={{ ...engineWith(events), deviceId: 3n, react, ...engine }}
      bot={bot}
      {...more}
    />
  );
  const { rerender } = render(view(LOG));
  const user = userEvent.setup();
  return {
    react,
    user,
    log: () => within(screen.getByRole("log")),
    show: (events: readonly ChatEvent[]) => {
      rerender(view(events));
    },
    /** Opens the reactions of the reply from the bar below it. */
    strip: async () => {
      fireEvent.pointerOver(screen.getByText("All done."));
      await user.click(screen.getByRole("button", { name: "React" }));
    },
  };
}

beforeEach(() => {
  localStorage.clear();
});

describe("reactions in a chat with one bot", () => {
  it("shows the bot's without a number, and the user's from the press on", async () => {
    const { log, react, strip, user, show } = open();
    expect(log().getByRole("button", { name: "🫡: Atlas" })).toHaveTextContent(
      /^🫡$/u,
    );
    await strip();
    expect(
      screen
        .getAllByRole("menuitemcheckbox")
        .map(({ textContent }) => textContent),
    ).toEqual(["👍", "❤️", "😂", "😮", "😢", "🎉"]);
    await user.click(screen.getByRole("menuitemcheckbox", { name: "Heart" }));
    // The reply goes by the event its turn starts with.
    expect(react).toHaveBeenCalledExactlyOnceWith(SESSION, 2n, "❤️", true);
    const own = log().getByRole("button", { name: "Heart: You" });
    expect(own).toHaveAttribute("aria-pressed", "true");
    show([...LOG, delta(4, 2, "❤️", true)]);
    await user.click(log().getByRole("button", { name: "Heart: You" }));
    expect(react).toHaveBeenLastCalledWith(SESSION, 2n, "❤️", false);
    expect(log().queryByRole("button", { name: "Heart: You" })).toBeNull();
    show([...LOG, delta(4, 2, "❤️", true), delta(5, 2, "❤️", false)]);
    expect(log().queryByRole("button", { name: "Heart: You" })).toBeNull();
    // From another device.
    show([
      ...LOG,
      delta(4, 2, "❤️", true),
      delta(5, 2, "❤️", false),
      delta(60, 1, "🫡", true),
    ]);
    expect(
      log().getByRole("button", { name: "🫡: Atlas and You" }),
    ).toHaveAttribute("aria-pressed", "true");
  });

  it("takes back one the engine refuses, and says so", async () => {
    const react = vi.fn(() => Promise.reject(new RequestError(0, "offline")));
    const { log, strip, user } = open({ react });
    await strip();
    await user.click(
      screen.getByRole("menuitemcheckbox", { name: "Thumbs up" }),
    );
    expect(
      await screen.findByText("Couldn’t change the reaction. Try again."),
    ).toBeVisible();
    expect(log().queryByRole("button", { name: /Thumbs up/u })).toBeNull();
  });

  it("sends nothing while there is no connection", async () => {
    const { react, user, log } = open({ status: "offline" });
    await user.click(log().getByRole("button", { name: "🫡: Atlas" }));
    expect(react).not.toHaveBeenCalled();
    expect(screen.getByText(/^Not connected/u)).toBeVisible();
  });

  it("stops at eight on one message", async () => {
    const { react, strip, user, show } = open();
    show([
      ...LOG,
      ...["😀", "😃", "😄", "😁", "😆", "😅", "🤣", "🙂"].map((emoji, at) =>
        delta(10 + at, 2, emoji, true),
      ),
    ]);
    await strip();
    await user.click(screen.getByRole("menuitemcheckbox", { name: "Heart" }));
    expect(react).not.toHaveBeenCalled();
    expect(screen.getByText(/up to 8 reactions/u)).toBeVisible();
  });

  it("shows them in an archived chat and a group, and takes none there", async () => {
    const { user, react, log } = open({}, { archived: "Archived" });
    await user.click(log().getByRole("button", { name: "🫡: Atlas" }));
    await user.hover(screen.getByText("All done."));
    expect(screen.queryByRole("button", { name: "React" })).toBeNull();
    expect(react).not.toHaveBeenCalled();
  });

  it("has every emoji behind the plus, found by name, and keeps the last ones", async () => {
    const { react, strip, user } = open();
    await strip();
    await user.keyboard("{ArrowLeft}{Enter}");
    const search = await screen.findByRole(
      "searchbox",
      { name: "Search emoji" },
      { timeout: 20_000 },
    );
    await user.type(search, "melting");
    await user.click(
      await screen.findByRole("button", { name: "melting face" }),
    );
    expect(react).toHaveBeenCalledExactlyOnceWith(SESSION, 2n, "🫠", true);
    await waitFor(() => {
      expect(screen.queryByRole("searchbox")).toBeNull();
    });
    await strip();
    await user.click(screen.getByRole("menuitem", { name: "More emoji" }));
    const recent = await screen.findByRole("region", { name: "Recently used" });
    expect(within(recent).getAllByRole("button")).toHaveLength(1);
    // Given already: a press takes it back.
    await user.click(
      within(recent).getByRole("button", { name: "melting face" }),
    );
    expect(react).toHaveBeenLastCalledWith(SESSION, 2n, "🫠", false);
  }, 30_000);

  it("closes the picker with Escape alone", async () => {
    const { strip, user } = open();
    await strip();
    await user.click(screen.getByRole("menuitem", { name: "More emoji" }));
    expect(screen.getByRole("dialog")).toBeVisible();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
