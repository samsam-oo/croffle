import { act, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { Bot } from "../connection";
import { Reply } from "./Reply";
import type { Reply as ReplyData } from "./timeline";

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };
const engine = { deviceId: 3n };

/**
 * Motion as the reader set it, and animation frames that run only when a
 * test says.
 */
function browser({ reduced = false } = {}) {
  vi.stubGlobal("matchMedia", (media: string) => ({
    matches: reduced && media.includes("reduced-motion"),
    media,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  }));
  let next = 1;
  let queue = new Map<number, FrameRequestCallback>();
  let time = 0;
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    const id = next;
    next += 1;
    queue.set(id, callback);
    return id;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => {
    queue.delete(id);
  });
  return {
    /** Runs the frame that comes `gap` ms after the last one. */
    frame: (gap = 1000 / 60) => {
      act(() => {
        time += gap;
        const due = queue;
        queue = new Map();
        for (const callback of due.values()) {
          callback(time);
        }
      });
    },
  };
}

function reply(fields: Partial<ReplyData> = {}): ReplyData {
  return {
    type: "reply",
    key: "7",
    botId: 1n,
    turn: 6n,
    state: "streaming",
    text: "",
    actorId: 0n,
    code: "",
    fallbacks: [],
    beforeStep: false,
    ...fields,
  };
}

function view(data: ReplyData, live = false) {
  return (
    <ol>
      <Reply
        reply={data}
        bot={bot}
        engine={engine}
        start
        end
        time={undefined}
        live={live}
        onQuickActions={() => undefined}
      />
    </ol>
  );
}

/** The bubble that shows while the reply has no words to show yet. */
function waiting(): HTMLElement | null {
  return document.querySelector<HTMLElement>('[data-slot="reply-waiting"]');
}

/** The reply's text bubble, which takes focus for its Quick actions. */
function bubble(): HTMLElement | null {
  return document.querySelector<HTMLElement>("[aria-keyshortcuts]");
}

/** A frame so late that all that came is due, in ms. */
const CATCHUP_MS = 1000;

describe("Reply text as it arrives", () => {
  it("shows a reply that was already there at once", () => {
    browser();
    render(view(reply({ text: "Already **here**" })));
    render(view(reply({ key: "8", state: "done", text: "Stored" }), true));
    expect(screen.getByText("here")).toBeInTheDocument();
    expect(screen.getByText("Stored")).toBeInTheDocument();
    expect(document.querySelector("[data-revealing]")).toBeNull();
  });

  it("lets new words flow in behind the pieces and the stored rest", () => {
    const { frame } = browser();
    const { rerender } = render(view(reply({ text: "Roses are" })));
    rerender(view(reply({ text: "Roses are red, violets are blue" })));
    // Nothing jumps ahead of the flow, and nothing already shown goes.
    expect(bubble()).toHaveTextContent(/^Roses are$/u);
    expect(bubble()).toHaveAttribute("data-revealing", "true");
    expect(bubble()).toHaveAttribute("aria-busy", "true");

    frame();
    frame();
    frame();
    const partway = bubble()?.textContent ?? "";
    expect(partway.length).toBeGreaterThan("Roses are".length);
    expect("Roses are red, violets are blue".startsWith(partway)).toBe(true);
    frame(CATCHUP_MS);
    expect(bubble()).toHaveTextContent(/^Roses are red, violets are blue$/u);
    expect(bubble()).not.toHaveAttribute("data-revealing");
    expect(bubble()).not.toHaveAttribute("aria-busy");

    rerender(
      view(
        reply({ state: "done", text: "Roses are red, violets are blue, done" }),
      ),
    );
    expect(bubble()).toHaveTextContent(/^Roses are red, violets are blue$/u);
    frame();
    frame(CATCHUP_MS);
    expect(bubble()).toHaveTextContent(
      /^Roses are red, violets are blue, done$/u,
    );
  });

  it("brings a live reply's first words in from the typing dots", () => {
    const { frame } = browser();
    const { rerender } = render(view(reply(), true));
    const dots = waiting();
    expect(dots).toBeVisible();
    rerender(view(reply({ text: "Checking the calendar now." }), true));
    // The dots stay until a word shows: never an empty bubble.
    expect(waiting()).toBe(dots);
    expect(bubble()).toBeNull();
    expect(screen.queryByText(/Checking/u)).toBeNull();
    frame();
    frame();
    expect(waiting()).toBeNull();
    const first = bubble()?.textContent ?? "";
    expect(first).not.toBe("");
    expect("Checking the calendar now.".startsWith(first)).toBe(true);
    expect(first.length).toBeLessThan(26);
    frame(CATCHUP_MS);
    expect(bubble()).toHaveTextContent(/^Checking the calendar now\.$/u);
  });

  it.each([
    ["line breaks", "\n\n현재 상태를 확인했어요.", "현재 상태를 확인했어요."],
    ["a heading mark", "# 결과\n모두 통과했어요.", "결과모두 통과했어요."],
  ])(
    "keeps the dots until a character shows past leading %s",
    (_lead, text, whole) => {
      const { frame } = browser();
      const { rerender } = render(view(reply(), true));
      rerender(view(reply({ text }), true));
      let shownBefore = false;
      for (let count = 0; count < 60; count += 1) {
        frame();
        const shown = bubble();
        // Either the dots or the words, never both or neither.
        expect(waiting() === null).toBe(shown !== null);
        if (shown === null) {
          // Once the bubble shows, it stays.
          expect(shownBefore).toBe(false);
        } else {
          shownBefore = true;
          // Never an empty bubble: it opens with a word's first grapheme.
          expect(shown).toHaveTextContent(/\S/u);
        }
      }
      expect(bubble()).toHaveTextContent(whole);
    },
  );

  it.each([
    ["done", {}, null],
    ["stopped", { actorId: 3n }, /Reply stopped by you/u],
    ["failed", { code: "unavailable" }, /Reply failed/u],
  ] as const)(
    "takes the dots away when the reply is %s without a word",
    (state, fields, said) => {
      browser();
      const { rerender } = render(view(reply(), true));
      expect(waiting()).toBeVisible();
      rerender(view(reply({ state, ...fields }), true));
      expect(waiting()).toBeNull();
      expect(bubble()).toBeNull();
      if (said !== null) {
        expect(screen.getByText(said)).toBeInTheDocument();
      }
    },
  );

  it("shows all that arrived at once when stopped or failed", () => {
    const { frame } = browser();
    const { rerender } = render(view(reply({ text: "Half" })));
    rerender(view(reply({ text: "Half an answer" })));
    frame();
    rerender(
      view(reply({ state: "stopped", text: "Half an answer", actorId: 3n })),
    );
    expect(bubble()).toHaveTextContent(/^Half an answer$/u);
    expect(screen.getByText(/Reply stopped by you/u)).toBeInTheDocument();

    rerender(view(reply({ text: "Half an answer, then" })));
    rerender(view(reply({ state: "failed", text: "Half an answer, then" })));
    expect(bubble()).toHaveTextContent(/^Half an answer, then$/u);
  });

  it("names the account it switched to, or only its provider when unknown", () => {
    browser();
    const data = reply({
      fallbacks: [
        { provider: "codex", account: "12" },
        { provider: "claude", account: "34" },
      ],
    });
    render(
      <ol>
        <Reply
          reply={data}
          bot={bot}
          accounts={new Map([[12, "Codex account Work"]])}
          engine={engine}
          start
          end
          time={undefined}
          onQuickActions={() => undefined}
        />
      </ol>,
    );
    expect(
      screen.getByText("Switched to Codex account Work"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Switched to another Claude account"),
    ).toBeInTheDocument();
  });

  it("shows every piece at once with reduced motion", () => {
    browser({ reduced: true });
    const { rerender } = render(view(reply({ text: "One" }), true));
    expect(bubble()).toHaveTextContent(/^One$/u);
    rerender(view(reply({ text: "One two three" }), true));
    expect(bubble()).toHaveTextContent(/^One two three$/u);
    expect(bubble()).not.toHaveAttribute("data-revealing");
  });
});
