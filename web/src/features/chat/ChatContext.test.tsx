import { create } from "@bufbuild/protobuf";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { ChatContext } from "./ChatContext";

const base = {
  sessionId: 19n,
  engineKey: "test",
  ref: null,
  bot: "Maple",
  pin: undefined,
  replying: false,
  events: [],
  accounts: new Map([
    [3, "Codex account Work"],
    [4, "Claude Code account Home"],
  ]),
};

const reading = {
  account_id: 3,
  used_tokens: 50,
  window_tokens: 200,
  compact_count: 0,
  compact_kind: null,
  compact_at_ms: null,
  before_tokens: null,
  status: "idle",
  can_compact: true,
  auto_compact: true,
  keep_warm: true,
  recall: true,
};

describe("Context in a direct chat", () => {
  it("names the fallback that answered and targets that account, not a newer default", async () => {
    const user = userEvent.setup();
    let compacted = false;
    const calls: string[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/chat/compact") {
        if (typeof init.body !== "string") throw new Error("expected JSON");
        calls.push(init.body);
        compacted = true;
      }
      return Promise.resolve(
        Response.json(
          compacted
            ? {
                ...reading,
                can_compact: false,
                compact_kind: "native",
                compact_count: 1,
                before_tokens: 50,
                used_tokens: null,
              }
            : reading,
        ),
      );
    });
    render(<ChatContext {...base} />);
    const trigger = await screen.findByRole("button", { name: "Context" });
    expect(trigger).toHaveAccessibleDescription("50 of 200 tokens used (25%)");
    await user.click(trigger);
    expect(screen.getByRole("dialog", { name: "Context" })).toHaveTextContent(
      "Codex account Work",
    );
    const compact = screen.getByRole("button", { name: "Compact now" });
    await user.click(compact);
    expect(calls.map((body) => JSON.parse(body) as unknown)).toEqual([
      { session_id: 19, account_id: 3 },
    ]);
    expect(await screen.findByText("No current reading")).toBeVisible();
    expect(screen.getByText(/50 tokens before/u)).toBeVisible();
    expect(compact).toBeDisabled();
  });

  it("ignores a late reading from before a fast turn and never invents a window", async () => {
    let finish: (value: Response) => void;
    const first = new Promise<Response>((resolve) => {
      finish = resolve;
    });
    const fetcher = vi
      .fn()
      .mockReturnValueOnce(first)
      .mockImplementation(() =>
        Promise.resolve(
          Response.json({ ...reading, used_tokens: 87, window_tokens: null }),
        ),
      );
    vi.stubGlobal("fetch", fetcher);
    const { rerender } = render(<ChatContext {...base} />);
    const reply = create(EventSchema, {
      sessionId: 19n,
      cursor: 11n,
      kind: "assistant",
    });
    rerender(<ChatContext {...base} events={[reply]} />);
    const trigger = await screen.findByRole("button", { name: "Context" });
    await act(async () => {
      finish(Response.json(reading));
      await first;
    });
    expect(trigger).toHaveAccessibleDescription(
      "87 tokens used · Limit unknown",
    );
  });

  it("keeps pending usage out of the meter and disables another compaction", async () => {
    vi.stubGlobal("fetch", () =>
      Promise.resolve(
        Response.json({ ...reading, status: "ready", can_compact: false }),
      ),
    );
    render(<ChatContext {...base} />);
    const trigger = await screen.findByRole("button", { name: "Context" });
    expect(trigger).toHaveAccessibleDescription("No current reading");
    await userEvent.setup().click(trigger);
    expect(screen.getByText(/ready for your next message/u)).toBeVisible();
    expect(screen.getByRole("button", { name: "Compact now" })).toBeDisabled();
  });

  it("saves one bot switch without changing the others and reports a rejected save", async () => {
    const user = userEvent.setup();
    const settings: unknown[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/chat/context/settings") {
        if (typeof init.body !== "string") throw new Error("expected JSON");
        settings.push(JSON.parse(init.body) as unknown);
        return Promise.resolve(
          settings.length === 1
            ? Response.json({ ok: true })
            : Response.json({ error: "unavailable" }, { status: 503 }),
        );
      }
      return Promise.resolve(
        Response.json({ ...reading, keep_warm: settings.length === 0 }),
      );
    });
    render(<ChatContext {...base} />);
    await user.click(await screen.findByRole("button", { name: "Context" }));
    const warm = screen.getByRole("switch", { name: "Keep Warm" });
    const auto = screen.getByRole("switch", { name: "Auto Compact" });
    await user.click(warm);
    await waitFor(() => {
      expect(warm).not.toBeChecked();
    });
    await user.click(auto);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /could not save/i,
    );
    expect(auto).toBeChecked();
    expect(warm).not.toBeChecked();
    expect(settings).toEqual([
      { session_id: 19, auto_compact: true, keep_warm: false, recall: true },
      { session_id: 19, auto_compact: false, keep_warm: false, recall: true },
    ]);
  });

  it("turns recall off and on, keeps the other switches, and rolls back a rejected save", async () => {
    const user = userEvent.setup();
    const settings: unknown[] = [];
    let stored: unknown = true;
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/chat/context/settings") {
        if (typeof init.body !== "string") throw new Error("expected JSON");
        const body = JSON.parse(init.body) as Record<string, unknown>;
        settings.push(body);
        if (settings.length === 3) {
          return Promise.resolve(
            Response.json({ error: "unavailable" }, { status: 503 }),
          );
        }
        stored = body["recall"];
        return Promise.resolve(Response.json({ ok: true }));
      }
      return Promise.resolve(
        Response.json({ ...reading, auto_compact: false, recall: stored }),
      );
    });
    render(<ChatContext {...base} />);
    await user.click(await screen.findByRole("button", { name: "Context" }));
    const recall = screen.getByRole("switch", {
      name: "Recall notes and other chats",
    });
    expect(recall).toBeChecked();
    await user.click(recall);
    await waitFor(() => {
      expect(recall).not.toBeChecked();
    });
    await user.click(recall);
    await waitFor(() => {
      expect(recall).toBeChecked();
    });
    await user.click(recall);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /could not save/i,
    );
    expect(recall).toBeChecked();
    expect(screen.getByRole("switch", { name: "Keep Warm" })).toBeChecked();
    expect(
      screen.getByRole("switch", { name: "Auto Compact" }),
    ).not.toBeChecked();
    expect(settings).toEqual(
      [false, true, false].map((value) => ({
        session_id: 19,
        auto_compact: false,
        keep_warm: true,
        recall: value,
      })),
    );
  });

  it("hides recall and leaves it out of saves on an engine without it", async () => {
    const user = userEvent.setup();
    const settings: unknown[] = [];
    // JSON drops an undefined field.
    const older = { ...reading, recall: undefined };
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/chat/context/settings") {
        if (typeof init.body !== "string") throw new Error("expected JSON");
        settings.push(JSON.parse(init.body) as unknown);
        return Promise.resolve(Response.json({ ok: true }));
      }
      return Promise.resolve(
        Response.json({ ...older, keep_warm: settings.length === 0 }),
      );
    });
    render(<ChatContext {...base} />);
    await user.click(await screen.findByRole("button", { name: "Context" }));
    const warm = screen.getByRole("switch", { name: "Keep Warm" });
    expect(screen.queryByRole("switch", { name: /recall/i })).toBeNull();
    await user.click(warm);
    await waitFor(() => {
      expect(warm).not.toBeChecked();
    });
    expect(settings).toEqual([
      { session_id: 19, auto_compact: true, keep_warm: false },
    ]);
  });

  it("stops polling when a compacting job becomes ready", async () => {
    vi.useFakeTimers();
    try {
      let attempts = 0;
      vi.stubGlobal("fetch", () => {
        attempts += 1;
        return Promise.resolve(
          Response.json({
            ...reading,
            can_compact: false,
            status: attempts < 3 ? "compacting" : "ready",
          }),
        );
      });
      render(<ChatContext {...base} />);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(0);
      });
      fireEvent.click(screen.getByRole("button", { name: "Context" }));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(0);
      });
      expect(screen.getByText("Compacting context…")).toBeVisible();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(2000);
      });
      expect(screen.getByText(/ready for your next message/u)).toBeVisible();
      const done = attempts;
      await act(async () => {
        await vi.advanceTimersByTimeAsync(60_000);
      });
      expect(attempts).toBe(done);
    } finally {
      vi.useRealTimers();
    }
  });
});
