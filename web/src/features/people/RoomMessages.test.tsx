import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { Conversation } from "./Conversation";
import { RoomDrafts } from "./drafts";
import type { Local, Message, Result, RoomProps } from "./types";

const people = (messages: readonly Message[], id = "room"): Local => ({
  local: true,
  me: "lea",
  bot_id: 1,
  revision: 1,
  room: {
    id,
    title: "Weekend",
    host: "lea",
    status: "active",
    members: [
      { id: "lea", name: "Lea", bot: "Note", allow_bots: false },
      {
        id: "kai",
        name: "Kai",
        bot: null,
        allow_bots: false,
        bots: [
          { id: 1, name: "Scout", allow_bots: true },
          { id: 2, name: "Echo", allow_bots: true },
        ],
      },
    ],
    messages: [...messages],
  },
});

let ids = 0;
function post(author: string, text: string, more: Partial<Message> = {}) {
  ids += 1;
  return {
    id: `post${String(ids)}`,
    author,
    kind: "message",
    target: null,
    reply_to: null,
    text,
    via_bot: false,
    ...more,
  } satisfies Message;
}

function open(messages: readonly Message[], drafts?: RoomDrafts) {
  const run = vi.fn<RoomProps["run"]>().mockResolvedValue({});
  const props = { run, busy: false, pending: [], drafts };
  const view = render(<Conversation {...props} local={people(messages)} />);
  return {
    user: userEvent.setup(),
    run,
    log: screen.getByRole("log"),
    field: () => screen.getByRole<HTMLTextAreaElement>("textbox"),
    show: (next: readonly Message[], room?: string) => {
      view.rerender(<Conversation {...props} local={people(next, room)} />);
    },
    leave: view.unmount,
    reopen: () => render(<Conversation {...props} local={people(messages)} />),
  };
}

/** The bubble or quote that shows `text`. */
function bubble(text: string | RegExp) {
  const found = screen.getByText(text).closest("[aria-keyshortcuts]");
  if (!(found instanceof HTMLElement)) throw new Error("No bubble");
  return found;
}

/** Answers what the diagram's worker is asked with a drawing of its own. */
class Worker {
  onmessage: ((event: { data: unknown }) => void) | null = null;
  terminate = vi.fn();
  postMessage(request: { readonly source: string }) {
    asked.push(request.source);
    queueMicrotask(() => {
      const reply = vi
        .spyOn(window, "postMessage")
        .mockImplementation((data: unknown) => {
          this.onmessage?.({ data });
        });
      window.onmessage?.(new MessageEvent("message", { data: request }));
      reply.mockRestore();
    });
  }
}
let asked: string[] = [];

describe("what is written in a chat between people", () => {
  beforeEach(() => {
    asked = [];
  });

  it("shows as Markdown from a person, in a question, its answer and the quote of it", () => {
    const question = post("lea", "Which **day**?\n\n- Friday\n- Monday", {
      target: "kai",
      target_bot: 1,
    });
    const { log } = open([
      post("kai", "See `plan.md` and [the site](https://example.com/a)"),
      question,
      post("lea", "In between"),
      post("kai", "~~Monday~~ _Friday_", {
        kind: "reply",
        via_bot: true,
        author_bot: 1,
        reply_to: question.id,
      }),
    ]);
    expect(within(log).getByText("plan.md").tagName).toBe("CODE");
    expect(within(log).getByRole("link", { name: "the site" })).toHaveAttribute(
      "href",
      "https://example.com/a",
    );
    const answer = screen.getByRole("article", { name: "Bot Scout · Kai" });
    expect(
      within(answer).getByText("Friday", { selector: "em" }),
    ).toBeVisible();
    expect(
      within(answer).getByText("Monday", { selector: "del" }),
    ).toBeVisible();
    const quote = answer.querySelector("blockquote");
    expect(quote).toHaveTextContent(/^Lea \(you\) asked:\s*Which day\?/u);
    expect(quote?.querySelectorAll("li")).toHaveLength(2);
    expect(
      within(log).getAllByText("day", { selector: "strong" }),
    ).toHaveLength(2);
  });

  it("draws a finished mermaid block, and leaves one without its end as code", async () => {
    vi.stubGlobal("Worker", Worker);
    vi.stubGlobal(
      "OffscreenCanvas",
      class {
        getContext = () => null;
      },
    );
    await import("../chat/drawing.worker");
    open([
      post("kai", "```mermaid\nflowchart TD\n  A[Build] --> B[Ship]\n```"),
      post("kai", '```mermaid\npie\n  "a" : 1'),
    ]);
    await act(async () => {
      await import("../chat/Diagram");
      await new Promise((resolve) => {
        setTimeout(resolve);
      });
    });
    expect(asked).toEqual(["flowchart TD\n  A[Build] --> B[Ship]"]);
    expect(
      screen.getByRole("button", { name: "Open flowchart diagram" }),
    ).toBeVisible();
    expect(screen.queryByText(/flowchart TD/u)).toBeNull();
    expect(screen.getByText(/^pie/u).tagName).toBe("CODE");
  });

  it("stays text where it would run, load, or look like something else", () => {
    const hostile =
      "[win](javascript:alert(1)) [me](https://bank.example@evil.example) ![pic](https://evil.example/x.png) <img src=x onerror=alert(1)> pay\u202Eexe";
    const { log } = open([post("kai", hostile)]);
    expect(within(log).queryByRole("link")).toBeNull();
    expect(log.querySelector("img, script, iframe")).toBeNull();
    expect(bubble(/javascript/u)).toHaveTextContent(
      hostile.replace("\u202E", "U+202E"),
    );
  });

  it("copies the last answer of a bot by the shortcut, not what a person wrote after it", async () => {
    const question = post("lea", "Which day?", { target: "kai" });
    const { user, field } = open([
      question,
      post("kai", "On **Friday**", {
        kind: "reply",
        via_bot: true,
        author_bot: 1,
        reply_to: question.id,
      }),
      post("kai", "Great"),
    ]);
    await user.click(field());
    await user.keyboard("{Control>}{Shift>}C{/Shift}{/Control}");
    await expect(navigator.clipboard.readText()).resolves.toBe("On **Friday**");
  });

  it("offers to copy it as written and to quote it, but no link to it", async () => {
    const text = "**Lunch**\n\n- at _noon_";
    const { user, field, run } = open([post("kai", text)]);
    fireEvent.contextMenu(bubble("Lunch"));
    expect(
      screen.getAllByRole("menuitem").map((item) => item.textContent),
    ).toEqual(["Copy message", "Quote reply"]);
    await user.click(screen.getByRole("menuitem", { name: "Copy message" }));
    await expect(navigator.clipboard.readText()).resolves.toBe(text);

    // Whom the draft asks does not change with a quote in it.
    await user.type(field(), "@Echo Who comes?");
    fireEvent.contextMenu(bubble("Lunch"));
    await user.click(screen.getByRole("menuitem", { name: "Quote reply" }));
    expect(field()).toHaveValue(
      "@Echo\n> **Lunch**\n> \n> - at _noon_\n\nWho comes?",
    );
    expect(field()).toHaveFocus();
    expect(run).not.toHaveBeenCalled();
    await user.keyboard("{Enter}");
    expect(run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "> **Lunch**\n> \n> - at _noon_\n\nWho comes?",
      target: "kai",
      target_bot: 2,
      via_bot: false,
    });
  });

  it("never lets a quote send a draft that names no single bot", async () => {
    const { user, field } = open([post("kai", "Lunch?")]);
    await user.type(field(), "@Nobody hi");
    fireEvent.contextMenu(bubble("Lunch?"));
    await user.click(screen.getByRole("menuitem", { name: "Quote reply" }));
    expect(field()).toHaveValue("@Nobody hi\n\n> Lunch?\n\n");
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
  });
});

describe("writing in a chat between people", () => {
  it("formats like any message field, and sends the Markdown as typed", async () => {
    const { user, field, run } = open([]);
    await user.type(field(), "big news");
    field().setSelectionRange(0, 3);
    await user.keyboard("{Control>}b{/Control}");
    expect(field()).toHaveValue("**big** news");
    await user.click(screen.getByRole("button", { name: "Formatting" }));
    await user.click(screen.getByRole("button", { name: "Italic" }));
    expect(field()).toHaveValue("***big*** news");
    await user.keyboard("{Enter}");
    expect(run).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ text: "***big*** news", target: null }),
    );
  });

  it("highlights the bots a draft asks", async () => {
    const { user, field } = open([]);
    await user.type(field(), "@Echo and @Scout");
    const marks = document.querySelectorAll(".mention-highlight");
    expect([...marks].map((mark) => mark.textContent)).toEqual(["@Echo"]);
    expect(field()).toHaveAccessibleDescription(
      "Asking Echo (Kai) · Visible to everyone",
    );
  });

  it("reviews a private brief character by character, not as Markdown", async () => {
    const { user, field } = open([]);
    await user.type(field(), "@Scout hi");
    await user.click(screen.getByRole("button", { name: "@Scout" }));
    await user.click(screen.getByRole("button", { name: "Ask through Note" }));
    const brief = "**No** [Tuesday](https://example.com)\u200D\u202E\n- x";
    fireEvent.change(field(), { target: { value: brief } });
    await user.click(screen.getByRole("button", { name: "Review" }));
    const review = screen.getByRole("group", { name: "Review private brief" });
    expect(review.querySelector("pre")).toHaveProperty(
      "textContent",
      "**No** [Tuesday](https://example.com)U+200DU+202E\n- x",
    );
    expect(review.querySelector("strong, a, li")).toBeNull();
  });

  it("keeps an unsent message for its room", async () => {
    const { user, field, show } = open([], new RoomDrafts());
    await user.type(field(), "Later");
    show([], "other");
    expect(field()).toHaveValue("");
    await user.type(field(), "Elsewhere");
    show([]);
    expect(field()).toHaveValue("Later");
  });

  it("brings a message that failed back, also to a room left meanwhile", async () => {
    const { user, field, run, leave, reopen, log } = open([], new RoomDrafts());
    let fail!: (reason: Error) => void;
    run.mockReturnValueOnce(
      new Promise<Result>((_, reject) => {
        fail = reject;
      }),
    );
    await user.type(field(), "@Scout **Now?**{Enter}");
    expect(field()).toHaveValue("");
    expect(within(log).getByText("Now?")).toBeVisible();
    leave();
    await act(async () => {
      fail(new Error("offline"));
      await Promise.resolve();
    });
    reopen();
    expect(field()).toHaveValue("@Scout **Now?**");
    expect(screen.queryByText("Now?", { selector: "strong" })).toBeNull();
  });

  it("says that a message is still being sent only once it takes long", () => {
    vi.useFakeTimers();
    try {
      const { run, log, field } = open([]);
      run.mockReturnValueOnce(new Promise<Result>(() => undefined));
      fireEvent.change(field(), { target: { value: "Hi" } });
      fireEvent.click(screen.getByRole("button", { name: "Send message" }));
      expect(within(log).getByText("Sending")).toHaveClass("sr-only");
      act(() => {
        vi.advanceTimersByTime(1000);
      });
      expect(within(log).getByText("Sending…")).toBeVisible();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("the log of a chat between people", () => {
  it("offers the way back to the latest message to a reader further up", async () => {
    let top = 0;
    const isLog = (element: Element) => element.getAttribute("role") === "log";
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(2000);
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(500);
    vi.spyOn(Element.prototype, "scrollTop", "get").mockImplementation(
      () => top,
    );
    vi.spyOn(Element.prototype, "scrollTop", "set").mockImplementation(
      function (this: Element, value: number) {
        if (isLog(this)) top = Math.min(value, 1500);
      },
    );
    const { user, log, show } = open([post("kai", "One")]);
    expect(top).toBe(1500);
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();
    top = 300;
    fireEvent.scroll(log);
    show([post("kai", "One"), post("kai", "Two")]);
    expect(top).toBe(300);
    await user.click(screen.getByRole("button", { name: "Jump to latest" }));
    expect(top).toBe(1500);
    expect(log).toHaveFocus();
  });

  it("marks the post a link opened for a while only", () => {
    vi.useFakeTimers();
    try {
      const messages = [post("kai", "One"), post("kai", "Two")];
      render(
        <Conversation
          run={vi.fn()}
          busy={false}
          pending={[]}
          local={people(messages)}
          message={messages[0]?.id ?? null}
        />,
      );
      expect(bubble("One")).toHaveAttribute("aria-current", "true");
      expect(bubble("Two")).not.toHaveAttribute("aria-current");
      act(() => {
        vi.advanceTimersByTime(4000);
      });
      expect(bubble("One")).not.toHaveAttribute("aria-current");
      expect(screen.getAllByRole("article")[0]).toHaveFocus();
    } finally {
      vi.useRealTimers();
    }
  });
});
