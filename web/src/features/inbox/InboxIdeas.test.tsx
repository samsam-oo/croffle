import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type { Engine } from "../connection";
import { changed } from "../connection/changes";
import { InboxIdeas } from "./InboxIdeas";

function engine(key = "fake-device"): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key,
    bots: [
      { id: 1, name: "Scout", sessionId: 10n },
      { id: 7, name: "Ada", sessionId: 70n },
    ],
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
  };
}

function policy(bot_id: number, dream_zone: string) {
  return {
    bot_id,
    learning: {
      memory: true,
      dream: true,
      dream_hour: 3,
      dream_zone,
      skills: true,
      skill_steps: 5,
      auto_enable: true,
    },
  };
}

const review = { name: /review.*idea/iu };
const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

function visibility(state: DocumentVisibilityState) {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
  fireEvent(document, new Event("visibilitychange"));
}

afterEach(() => {
  vi.useRealTimers();
});

it("finds overnight ideas on return and push, and expires them without network polling", async () => {
  vi.useFakeTimers();
  const idea = "Compare <a> and <b>.";
  const batch = {
    bot_id: 1,
    ideas: [idea],
    expires_at_ms: Date.now() + 60_000,
  };
  let available = false;
  vi.stubGlobal("fetch", () =>
    Promise.resolve(Response.json({ bots: available ? [batch] : [] })),
  );
  render(<InboxIdeas engine={engine()} />);
  await advance(0);
  expect(screen.queryByRole("button", review)).toBeNull();
  visibility("hidden");
  available = true;
  visibility("visible");
  await advance(0);
  const preview = screen.getByRole("button", review);
  expect(preview).toHaveTextContent("Scout");
  expect(preview).toHaveTextContent(idea);
  expect(within(preview).queryByRole("link")).toBeNull();
  await advance(60_000);
  expect(screen.queryByRole("button", review)).toBeNull();
  expect(screen.queryByRole("heading", { name: "Ideas" })).toBeNull();

  // A later review is available while Inbox stays in front.
  const next = "Check tomorrow’s trains.";
  batch.ideas = [next];
  batch.expires_at_ms = Date.now() + 3_600_000;
  await advance(5 * 60_000);
  expect(screen.queryByRole("button", review)).toBeNull();
  changed("fake-device", [RpcMethod.AI_DREAMS_GET]);
  await advance(0);
  expect(screen.getByRole("button", review)).toHaveTextContent(next);
});

it("reviews all bots together and confirms only the edited prompt for the chosen bot and zone", async () => {
  const user = userEvent.setup();
  const expires = Date.now() + 8_000_000;
  const idea = "Summarize my notes.";
  const scout = { bot_id: 1, ideas: ["Plan a trip."], expires_at_ms: expires };
  const ada = { bot_id: 7, ideas: [idea], expires_at_ms: expires + 1 };
  const posts: unknown[] = [];
  let loadedPolicies = false;
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (path === "/api/ai/learning") {
      loadedPolicies = true;
      return Promise.resolve(
        Response.json({ bots: [policy(1, "UTC"), policy(7, "Asia/Seoul")] }),
      );
    }
    if (path !== "/api/ai/dreams") return Promise.reject(new Error(path));
    if (typeof init.body === "string") {
      posts.push(JSON.parse(init.body));
      return Promise.resolve(Response.json({ ok: true, id: 21 }));
    }
    return Promise.resolve(
      Response.json({ bots: posts.length === 0 ? [scout, ada] : [scout] }),
    );
  });
  render(<InboxIdeas engine={engine()} />);
  const preview = await screen.findByRole("button", review);
  expect(preview).toHaveTextContent("Scout");
  expect(preview).toHaveTextContent("Plan a trip.");
  expect(preview).not.toHaveTextContent(idea);
  expect(preview).toHaveTextContent(/2|\+1/u);
  expect(loadedPolicies).toBe(false);
  await user.click(preview);
  const dialog = within(await screen.findByRole("dialog", { name: "Ideas" }));
  await dialog.findByText(idea);
  expect(dialog.getByText("Scout")).toBeVisible();
  expect(dialog.getByText("Ada")).toBeVisible();
  const row = dialog.getByText(idea).closest("li");
  if (row === null) throw new Error("Missing Ada’s suggestion");
  const create = { name: "Create automation" };
  await user.click(within(row).getByRole("button", create));
  const prompt = () => dialog.getByRole("textbox", { name: "Prompt" });
  await user.type(prompt(), "Do not save this.");
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(posts).toEqual([]);
  await user.click(within(row).getByRole("button", create));
  expect(prompt()).toHaveValue("");
  const cron = dialog.getByRole("textbox", { name: "Cron expression" });
  await user.clear(cron);
  await user.type(cron, "0 10 * * FRI");
  const text = "Summarize this week’s notes.";
  await user.type(prompt(), text);
  scout.ideas = ["Compare fares."];
  visibility("hidden");
  visibility("visible");
  await dialog.findByText("Compare fares.");
  expect(prompt()).toHaveFocus();
  expect(prompt()).toHaveValue(text);
  await user.click(dialog.getByRole("combobox", { name: "Runs in" }));
  await user.click(dialog.getByRole("option", { name: "New chat each time" }));
  expect(posts).toEqual([]);
  await user.click(dialog.getByRole("button", { name: "Confirm automation" }));
  await dialog.findByText(
    "Ada: Automation created. Each run opens a new chat.",
  );
  expect(posts).toEqual([
    {
      bot_id: 7,
      idea,
      expires_at_ms: ada.expires_at_ms,
      op: "schedule",
      text,
      cron: "0 10 * * FRI",
      zone: "Asia/Seoul",
      new_chat: true,
    },
  ]);
});

it("keeps the confirmation open after snoozing the last idea", async () => {
  const user = userEvent.setup();
  const batch = {
    bot_id: 1,
    ideas: ["Plan a trip."],
    expires_at_ms: Date.now() + 8_000_000,
  };
  const posts: unknown[] = [];
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (path === "/api/ai/learning") {
      return Promise.resolve(Response.json({ bots: [policy(1, "UTC")] }));
    }
    if (typeof init.body === "string") {
      posts.push(JSON.parse(init.body));
      return Promise.resolve(Response.json({ ok: true }));
    }
    return Promise.resolve(
      Response.json({ bots: posts.length === 0 ? [batch] : [] }),
    );
  });
  render(<InboxIdeas engine={engine()} fallback={<p>No activity yet</p>} />);
  await user.click(await screen.findByRole("button", review));
  const dialog = within(await screen.findByRole("dialog", { name: "Ideas" }));
  await user.click(
    await dialog.findByRole("button", { name: "Later (1 hour)" }),
  );
  expect(await dialog.findByText("Scout: Hidden for one hour.")).toBeVisible();
  expect(posts).toEqual([
    {
      bot_id: 1,
      idea: "Plan a trip.",
      expires_at_ms: batch.expires_at_ms,
      op: "later",
    },
  ]);
  await user.click(dialog.getByRole("button", { name: "Close" }));
  expect(screen.getByText("No activity yet")).toBeVisible();
  expect(screen.queryByRole("button", review)).toBeNull();
});

it("ignores a late reply from the previous account even when bot IDs match", async () => {
  vi.useFakeTimers();
  let oldPending = false;
  vi.stubGlobal("fetch", (_path: string, init: RequestInit) => {
    const old =
      new Headers(init.headers).get("Authorization") === "Bearer fake-old";
    const batch = {
      bot_id: 1,
      ideas: [old ? "Private old idea" : "New account idea"],
      expires_at_ms: Date.now() + 60_000,
    };
    const response = Response.json({ bots: [batch] });
    if (!old) return Promise.resolve(response);
    oldPending = true;
    return new Promise<Response>((resolve) => {
      setTimeout(() => {
        oldPending = false;
        resolve(response);
      }, 1000);
    });
  });
  const view = render(<InboxIdeas engine={engine("fake-old")} />);
  await advance(0);
  expect(oldPending).toBe(true);
  view.rerender(<InboxIdeas engine={engine("fake-new")} />);
  await advance(0);
  expect(screen.getByRole("button", review)).toHaveTextContent(
    "New account idea",
  );
  await advance(1000);
  expect(oldPending).toBe(false);
  expect(screen.getByRole("button", review)).toHaveTextContent(
    "New account idea",
  );
  expect(screen.queryByText("Private old idea")).toBeNull();
});
