/// <reference lib="es2024.promise" />

import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { stubExits } from "../../test/exits";
import type { BotReplyPage, Engine } from "../connection";
import { BotReply } from "./BotReply";
import type { BotWait } from "./botWaits";

const SESSION = 10n;
const wait: BotWait = {
  handoff_id: 1,
  job_id: 2,
  source_bot_id: 3,
  target_bot_id: 4,
  target_session_id: 11,
  source_turn: 6,
  created_at_ms: 1000,
  source_bot_name: "Mocha",
  target_bot_name: "Berry",
  target_session_title: "Exhibition copy",
  target_hidden: true,
  source_rewound: false,
  report_turn: 12,
  ended_at_ms: 2000,
  state: "done",
  phase: "done",
  handoff_state: "done",
  reply_truncated: true,
};

function page(
  text: string,
  offset = 0,
  next: number | null = null,
): BotReplyPage {
  return {
    job_id: wait.job_id,
    target_bot_id: wait.target_bot_id,
    target_bot_name: wait.target_bot_name,
    text,
    offset,
    next,
  };
}

function pending<T>() {
  return Promise.withResolvers<T>();
}

function setup() {
  const botReply = vi.fn<NonNullable<Engine["botReply"]>>();
  const send = vi.fn<Engine["send"]>();
  const engine: Pick<Engine, "key" | "log" | "botReply" | "send"> = {
    key: "fake-device-key",
    send,
    botReply,
  };
  return { engine, botReply, send, user: userEvent.setup() };
}

const opener = () =>
  screen.getByRole("button", { name: "View Berry's full reply" });

const failed =
  "Could not load the full reply. Check the connection and try again.";

describe("BotReply", () => {
  it("reads only when opened, shows the whole reply safely, and never resends it", async () => {
    const { engine, botReply, send, user } = setup();
    const first = pending<BotReplyPage>();
    const beginning = "# Spring\n\n**Full result**.\n\n";
    const next = new TextEncoder().encode(beginning).byteLength;
    botReply
      .mockReturnValueOnce(first.promise)
      .mockResolvedValueOnce(
        page(
          'Last paragraph.\n\n<script>alert("unsafe")</script>\n\n![tracking](https://example.com/image.png)\n\n[unsafe](javascript:alert(1))',
          next,
        ),
      );
    const { rerender } = render(
      <BotReply engine={engine} sessionId={SESSION} wait={wait} />,
    );
    const trigger = opener();
    expect(botReply).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    await user.click(trigger);
    const dialog = screen.getByRole("dialog", { name: "Berry's full reply" });
    expect(dialog).toHaveAccessibleDescription(
      "The reply was long, so only the beginning was passed to Mocha.",
    );
    expect(within(dialog).getByRole("status")).toHaveTextContent(
      "Loading the full reply…",
    );
    expect(dialog).toHaveFocus();
    expect(botReply).toHaveBeenCalledExactlyOnceWith(
      SESSION,
      wait.job_id,
      0,
      expect.any(AbortSignal),
    );

    // Event snapshots replace these objects without changing the reply read.
    rerender(
      <BotReply
        engine={{ ...engine }}
        sessionId={SESSION}
        wait={{ ...wait }}
      />,
    );
    expect(botReply).toHaveBeenCalledTimes(1);
    await act(async () => {
      first.resolve(page(beginning, 0, next));
      await first.promise;
    });
    expect(await within(dialog).findByText("Last paragraph.")).toBeVisible();
    expect(within(dialog).getByText("Full result").tagName).toBe("STRONG");
    expect(dialog.querySelector("script, img, a")).toBeNull();
    expect(within(dialog).queryByRole("status")).not.toBeInTheDocument();
    expect(botReply).toHaveBeenNthCalledWith(
      2,
      SESSION,
      wait.job_id,
      next,
      expect.any(AbortSignal),
    );

    rerender(
      <BotReply
        engine={{ ...engine }}
        sessionId={SESSION}
        wait={{ ...wait }}
      />,
    );
    expect(botReply).toHaveBeenCalledTimes(2);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
    expect(send).not.toHaveBeenCalled();
  });

  it("shows a readable failure and retries the read, never the message", async () => {
    const { engine, botReply, send, user } = setup();
    botReply
      .mockRejectedValueOnce(new Error("private transport detail"))
      .mockResolvedValueOnce(page("The full reply is here."));
    render(<BotReply engine={engine} sessionId={SESSION} wait={wait} />);

    await user.click(opener());
    expect(await screen.findByRole("alert")).toHaveTextContent(failed);
    expect(
      screen.queryByText(/private transport detail/u),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("The full reply is here.")).toBeVisible();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(botReply).toHaveBeenCalledTimes(2);
    expect(botReply.mock.calls.map((call) => call.slice(0, 3))).toEqual([
      [SESSION, wait.job_id, 0],
      [SESSION, wait.job_id, 0],
    ]);
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(send).not.toHaveBeenCalled();
  });

  it("aborts on close and cannot replace a reopened reply with an older read", async () => {
    stubExits();
    const { engine, botReply, send, user } = setup();
    const old = pending<BotReplyPage>();
    botReply
      .mockReturnValueOnce(old.promise)
      .mockResolvedValueOnce(page("The newly opened reply."));
    render(<BotReply engine={engine} sessionId={SESSION} wait={wait} />);

    await user.click(opener());
    const dialog = screen.getByRole("dialog");
    const layer = dialog.closest('[data-slot="dialog-overlay"]');
    if (layer === null) throw new Error("the dialog has no exit layer");
    const signal = botReply.mock.calls[0]?.[3];
    expect(signal?.aborted).toBe(false);
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(signal?.aborted).toBe(true);
    const exit = new Event("animationend", { bubbles: true });
    Object.defineProperty(exit, "animationName", { value: "exit" });
    fireEvent(layer, exit);
    await waitFor(() => {
      expect(dialog).not.toBeInTheDocument();
    });
    await user.click(opener());
    expect(await screen.findByText("The newly opened reply.")).toBeVisible();
    await act(async () => {
      old.resolve(page("Stale reply from before closing."));
      await old.promise;
    });
    expect(
      screen.queryByText("Stale reply from before closing."),
    ).not.toBeInTheDocument();
    expect(screen.getByText("The newly opened reply.")).toBeVisible();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(send).not.toHaveBeenCalled();
  });

  it("discards the previous text on close and loads afresh on reopening", async () => {
    const { engine, botReply, send, user } = setup();
    const next = pending<BotReplyPage>();
    botReply
      .mockResolvedValueOnce(page("The previous full reply."))
      .mockReturnValueOnce(next.promise);
    render(<BotReply engine={engine} sessionId={SESSION} wait={wait} />);

    await user.click(opener());
    expect(await screen.findByText("The previous full reply.")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(
      screen.queryByText("The previous full reply."),
    ).not.toBeInTheDocument();
    await user.click(opener());
    expect(screen.getByRole("status")).toHaveTextContent(
      "Loading the full reply…",
    );
    expect(
      screen.queryByText("The previous full reply."),
    ).not.toBeInTheDocument();
    expect(botReply).toHaveBeenCalledTimes(2);
    await act(async () => {
      next.resolve(page("The newly read full reply."));
      await next.promise;
    });
    expect(await screen.findByText("The newly read full reply.")).toBeVisible();
    expect(send).not.toHaveBeenCalled();
  });

  it.each(["job", "session", "pairing", "log"] as const)(
    "aborts and closes the old reader when its %s changes",
    async (change) => {
      const { engine, botReply, send, user } = setup();
      const old = pending<BotReplyPage>();
      botReply.mockReturnValue(old.promise);
      const { rerender } = render(
        <BotReply engine={engine} sessionId={SESSION} wait={wait} />,
      );
      await user.click(opener());
      const signal = botReply.mock.calls[0]?.[3];
      rerender(
        <BotReply
          engine={{
            ...engine,
            ...(change === "pairing" && { key: "another-fake-key" }),
            ...(change === "log" && { log: 1 }),
          }}
          sessionId={change === "session" ? SESSION + 1n : SESSION}
          wait={change === "job" ? { ...wait, job_id: 9 } : wait}
        />,
      );
      expect(signal?.aborted).toBe(true);
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      await act(async () => {
        old.resolve(page("The old chat's reply."));
        await old.promise;
      });
      expect(
        screen.queryByText("The old chat's reply."),
      ).not.toBeInTheDocument();
      expect(botReply).toHaveBeenCalledTimes(1);
      expect(send).not.toHaveBeenCalled();
    },
  );

  it("aborts an unfinished read when removed from the log", async () => {
    const { engine, botReply, user } = setup();
    const reading = pending<BotReplyPage>();
    botReply.mockReturnValue(reading.promise);
    const { unmount } = render(
      <BotReply engine={engine} sessionId={SESSION} wait={wait} />,
    );
    await user.click(opener());
    const signal = botReply.mock.calls[0]?.[3];
    unmount();
    expect(signal?.aborted).toBe(true);
    await act(async () => {
      reading.resolve(page("No longer open."));
      await reading.promise;
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it.each([null, "   "])(
    "uses readable bot names when names are %s",
    async (name) => {
      const { engine, botReply, user } = setup();
      botReply.mockResolvedValue(page("Full reply."));
      render(
        <BotReply
          engine={engine}
          sessionId={SESSION}
          wait={{ ...wait, source_bot_name: name, target_bot_name: name }}
        />,
      );
      await user.click(
        screen.getByRole("button", { name: "View Unknown bot's full reply" }),
      );
      const dialog = screen.getByRole("dialog", {
        name: "Unknown bot's full reply",
      });
      expect(dialog).toHaveAccessibleDescription(
        "The reply was long, so only the beginning was passed to Unknown bot.",
      );
      expect(await within(dialog).findByText("Full reply.")).toBeVisible();
    },
  );
});
