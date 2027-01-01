import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { cloneElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../../i18n";
import type { NotificationAlert } from "../../liveNotifications";
import type { Question } from "../chat/asking/types";
import type { Engine } from "../connection";
import { CHANNEL_APPROVALS_ID, navigate } from "../shell/navigation";
import { NotificationBanner } from "./NotificationBanner";

const KEY = "fake-device-key-for-tests-only";
const BINDING = "a".repeat(32);
const ASKED = "1".repeat(32);

const REPLY: NotificationAlert = {
  binding: BINDING,
  session_id: "21",
  kind: "reply_finished",
  title: "Research",
  body: "The itinerary is ready.",
};
const QUESTION: NotificationAlert = {
  binding: BINDING,
  session_id: "12",
  kind: "answer_needed",
  title: "Weekly · Scout · Answer needed",
  body: "Which day works best?",
};

const APPROVAL: NotificationAlert = {
  ...QUESTION,
  approval: true,
  title: "Weekly · Scout · Approval needed",
  body: "Open the chat to review this request.",
};

const asking = (mode: "text" | "boolean" | "choice"): NotificationAlert => ({
  ...QUESTION,
  question: { request_id: ASKED, mode },
});

const send = vi.fn<Engine["send"]>();
const server = {
  question: null as Question | null,
  answers: [] as unknown[],
  /** Holds the pairing check, the first step of everything sent. */
  gate: Promise.resolve(),
};

beforeEach(() => {
  send.mockReset().mockReturnValue(true);
  server.question = null;
  server.answers = [];
  server.gate = Promise.resolve();
  vi.stubGlobal("fetch", async (path: string, init: RequestInit) => {
    if (path === "/api/notifications/binding") {
      await server.gate;
      return Response.json({ binding: BINDING });
    }
    if (path !== "/api/asking") return new Response(null, { status: 404 });
    if (typeof init.body === "string") {
      server.answers.push(JSON.parse(init.body));
      return Response.json({ ok: true });
    }
    return Response.json({
      requests:
        server.question === null
          ? []
          : [
              {
                request_id: ASKED,
                session_id: QUESTION.session_id,
                bot_id: "1",
                turn: "1",
                expires_at_ms: 1,
                prompt: { title: "Trip", questions: [server.question] },
              },
            ],
    });
  });
});

afterEach(() => {
  vi.useRealTimers();
});

function banner(
  alert: NotificationAlert,
  dismiss = vi.fn(),
  isCurrent: (key: string) => boolean = (key) => key === KEY,
) {
  return (
    <NotificationBanner
      alert={alert}
      dismiss={dismiss}
      hold={vi.fn()}
      names={[]}
      botIds={[]}
      engine={{ key: KEY, status: "online", send }}
      isCurrent={isCurrent}
    />
  );
}

/** A pairing check that stays under way until `open`. */
function closeGate() {
  let open: () => void = () => undefined;
  server.gate = new Promise((resolve) => {
    open = resolve;
  });
  return () => {
    open();
  };
}

const button = (name: string) => screen.getByRole("button", { name });
const answered = (answer: unknown) => [
  { request_id: ASKED, status: "answered", answers: { q: answer } },
];

describe("what an alert says", () => {
  it.each<[NotificationAlert, string, string]>([
    [QUESTION, "Answer needed", "Weekly · Scout"],
    [APPROVAL, "Approval needed", "Weekly · Scout"],
    [
      { ...QUESTION, title: "Answer needed · Answer needed" },
      "Answer needed",
      "Answer needed",
    ],
    [
      { ...REPLY, title: "Research · Scheduled", scheduled: true },
      "Scheduled",
      "Research",
    ],
    // Without its mark this is a name, not a type.
    [{ ...REPLY, title: "Bot · Scheduled" }, "New reply", "Bot · Scheduled"],
    [
      { ...REPLY, title: "Bot · Answer needed" },
      "New reply",
      "Bot · Answer needed",
    ],
  ])("names its type once, apart from the chat (%#)", (alert, label, name) => {
    render(banner(alert));
    const status = screen.getByRole("status");
    expect(status).toHaveTextContent(`${label} ${name} ${alert.body}`);
    expect(screen.getByRole("button", { name: /^Open chat/ })).toContainElement(
      status,
    );
  });

  it("takes the type off a title in either language, whichever the app has", async () => {
    const question = { ...QUESTION, title: "Weekly · Scout · 답변 필요" };
    const view = render(banner(question));
    const shows = (text: string) => {
      expect(screen.getByRole("status")).toHaveTextContent(
        `${text} ${QUESTION.body}`,
      );
    };
    shows("Answer needed Weekly · Scout");
    try {
      await act(() => setLocale("ko"));
      shows("답변 필요 Weekly · Scout");
      view.rerender(banner(QUESTION));
      shows("답변 필요 Weekly · Scout");
      // Without a text to show, the engine repeats the type.
      view.rerender(banner({ ...question, body: "답변 필요" }));
      expect(screen.getAllByText("답변 필요")).toHaveLength(1);
    } finally {
      await act(() => setLocale("en"));
    }
  });

  it("opens the Inbox without treating a social alert as a question", async () => {
    const dismiss = vi.fn();
    render(
      banner(
        {
          ...QUESTION,
          session_id: "inbox",
          title: "Croffle",
          body: "Open your Inbox to see what’s new.",
        },
        dismiss,
      ),
    );
    expect(screen.queryByRole("group", { name: "Quick actions" })).toBeNull();
    expect(screen.queryByText("Answer needed")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: /^Open Inbox/ }));
    expect(location.pathname).toBe("/chats/inbox");
    expect(dismiss).toHaveBeenCalledOnce();
    expect(send).not.toHaveBeenCalled();
  });

  it("tells of a friend's post as a message, not as a question", () => {
    const alert = { ...QUESTION, title: "Weekend trip" };
    render(cloneElement(banner(alert), { friends: true }));
    expect(screen.getByText("New message")).toBeVisible();
    expect(screen.queryByText("Answer needed")).toBeNull();
    expect(screen.queryByRole("button", { name: "Reply" })).toBeNull();
    expect(button("Open in chat")).toBeVisible();
  });

  it("does not repeat the type where the question cannot be shown", () => {
    render(banner({ ...QUESTION, title: "Croffle", body: "Answer needed" }));
    expect(screen.getAllByText("Answer needed")).toHaveLength(1);
    expect(screen.getByText("Croffle")).toBeVisible();
  });

  it("offers only the chat for a question that needs its form", async () => {
    const dismiss = vi.fn();
    render(banner(QUESTION, dismiss));
    expect(screen.queryByRole("button", { name: "Answer" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Reply" })).toBeNull();
    await userEvent.click(button("Open in chat"));
    expect(location.pathname).toBe("/chats/12");
    expect(dismiss).toHaveBeenCalledOnce();
    expect(send).not.toHaveBeenCalled();
  });
});

describe("an approval", () => {
  function expectNothingToDecide() {
    // The alert itself and these two.
    expect(screen.getAllByRole("button")).toHaveLength(3);
    expect(button("Dismiss")).toBeVisible();
    expect(button("Review")).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();
  }

  it("can only be reviewed in its chat", async () => {
    const dismiss = vi.fn();
    render(banner(APPROVAL, dismiss));
    expectNothingToDecide();
    await userEvent.click(button("Review"));
    expect(location.pathname).toBe("/chats/12");
    expect(dismiss).toHaveBeenCalledOnce();
    expect(send).not.toHaveBeenCalled();
  });

  it.each([
    [APPROVAL, "Approval needed"],
    [QUESTION, "Answer needed"],
  ])(
    "from a channel shows the channel approvals over the open chat (%#)",
    async (alert, label) => {
      navigate("chat", "7");
      navigate("settings", "notifications");
      render(
        <>
          <aside id={CHANNEL_APPROVALS_ID} tabIndex={-1} />
          {banner({
            ...alert,
            session_id: "0",
            title: `Scout · ${label}`,
            body: "Open Croffle to review this request.",
          })}
        </>,
      );
      expectNothingToDecide();
      expect(
        screen.getByRole("button", { name: /^Open channel approvals/ }),
      ).toBeVisible();
      await userEvent.click(button("Review"));
      expect(location.pathname).toBe("/chats/7");
      expect(screen.getByRole("complementary")).toHaveFocus();
      expect(send).not.toHaveBeenCalled();
    },
  );
});

describe("replying in an alert", () => {
  it("sends once with Enter, keeps Shift+Enter as a new line and stays out of the chat", async () => {
    const user = userEvent.setup();
    const dismiss = vi.fn();
    render(banner(REPLY, dismiss));
    await user.click(button("Reply"));
    const field = screen.getByRole("textbox", { name: "Reply to Research" });
    expect(field).toHaveFocus();
    expect(button("Send")).toBeDisabled();
    await user.keyboard(" {Enter}");
    expect(send).not.toHaveBeenCalled();
    await user.clear(field);
    await user.keyboard("Thanks!{Shift>}{Enter}{/Shift}Book it.{Enter}{Enter}");
    await waitFor(() => {
      expect(dismiss).toHaveBeenCalledOnce();
    });
    expect(send).toHaveBeenCalledExactlyOnceWith(21n, "Thanks!\nBook it.");
    expect(location.pathname).toBe("/");
  });

  it("does not send with the Enter of an input method", async () => {
    render(banner(REPLY));
    await userEvent.click(button("Reply"));
    const field = screen.getByRole("textbox");
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "日本" } });
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    fireEvent.compositionEnd(field, { data: "日本" });
    fireEvent.keyUp(field, { key: "Enter" });
    // Safari ends the composition before it reports the key.
    fireEvent.compositionStart(field);
    fireEvent.compositionEnd(field, { data: "日本" });
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(field).not.toHaveAttribute("readonly");
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => {
      expect(send).toHaveBeenCalledExactlyOnceWith(21n, "日本");
    });
  });

  it("sends Hangul on a Mac with the Enter that ends its composition", async () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0)",
    );
    render(banner(REPLY));
    await userEvent.click(button("Reply"));
    const field = screen.getByRole("textbox");
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "네" } });
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    fireEvent.compositionEnd(field, { data: "네" });
    fireEvent.keyUp(field, { key: "Enter" });
    await waitFor(() => {
      expect(send).toHaveBeenCalledExactlyOnceWith(21n, "네");
    });
  });

  it("breaks the line with Enter on an iPhone, and sends with the button", async () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
      "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X)",
    );
    const user = userEvent.setup();
    render(banner(REPLY));
    await user.click(button("Reply"));
    expect(screen.getByRole("textbox")).toHaveAttribute(
      "enterkeyhint",
      "enter",
    );
    await user.keyboard("Thanks!{Enter}Book it.");
    expect(send).not.toHaveBeenCalled();
    await user.click(button("Send"));
    await waitFor(() => {
      expect(send).toHaveBeenCalledExactlyOnceWith(21n, "Thanks!\nBook it.");
    });
  });

  it("keeps the draft after a failure and sends again only when asked", async () => {
    const user = userEvent.setup();
    const dismiss = vi.fn();
    send.mockReturnValueOnce(false);
    render(banner(REPLY, dismiss));
    await user.click(button("Reply"));
    await user.keyboard("Thanks");
    await user.click(button("Send"));
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Not sent/);
    const field = screen.getByRole("textbox");
    expect(field).toHaveValue("Thanks");
    expect(field).toHaveFocus();
    expect(send).toHaveBeenCalledOnce();
    expect(dismiss).not.toHaveBeenCalled();
    await user.keyboard("!{Enter}");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await waitFor(() => {
      expect(dismiss).toHaveBeenCalledOnce();
    });
    expect(send).toHaveBeenLastCalledWith(21n, "Thanks!");
  });

  it("stays open while it sends, so a failure still shows with the draft", async () => {
    const user = userEvent.setup();
    const open = closeGate();
    const dismiss = vi.fn();
    send.mockReturnValueOnce(false);
    render(banner(REPLY, dismiss));
    await user.click(button("Reply"));
    await user.keyboard("Thanks{Enter}{Escape}");
    await user.click(button("Dismiss"));
    await user.click(screen.getByText(REPLY.body));
    expect(dismiss).not.toHaveBeenCalled();
    expect(location.pathname).toBe("/");
    open();
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Not sent/);
    expect(screen.getByRole("textbox")).toHaveValue("Thanks");
    await user.click(button("Dismiss"));
    expect(dismiss).toHaveBeenCalledOnce();
  });

  it("gives up on an engine that does not answer, and never sends later", async () => {
    vi.useFakeTimers();
    const open = closeGate();
    const dismiss = vi.fn();
    render(banner(REPLY, dismiss));
    fireEvent.click(button("Reply"));
    const field = screen.getByRole("textbox");
    fireEvent.change(field, { target: { value: "Thanks" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await act(() => vi.advanceTimersByTimeAsync(15_000));
    expect(screen.getByRole("alert")).toHaveTextContent(/^Not sent/);
    expect(field).toHaveValue("Thanks");
    open();
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(send).not.toHaveBeenCalled();
    expect(dismiss).not.toHaveBeenCalled();
    fireEvent.click(button("Dismiss"));
    expect(dismiss).toHaveBeenCalledOnce();
  });

  it("drops the draft on Escape and returns to its button", async () => {
    const user = userEvent.setup();
    const dismiss = vi.fn();
    render(banner(REPLY, dismiss));
    await user.click(button("Reply"));
    await user.keyboard("Never mind{Escape}");
    expect(button("Reply")).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(screen.getByRole("textbox")).toHaveValue("");
    expect(send).not.toHaveBeenCalled();
    expect(dismiss).not.toHaveBeenCalled();
  });
});

describe("answering in an alert", () => {
  it("sends a text to its question, never to the chat", async () => {
    const user = userEvent.setup();
    server.question = { id: "q", type: "text", title: "Which day?" };
    const dismiss = vi.fn();
    render(banner(asking("text"), dismiss));
    await user.click(button("Answer"));
    expect(screen.getByRole("textbox", { name: "Your answer" })).toHaveFocus();
    await user.keyboard("Friday{Enter}");
    await waitFor(() => {
      expect(dismiss).toHaveBeenCalledOnce();
    });
    expect(server.answers).toEqual(
      answered({ state: "answered", value: "Friday" }),
    );
    expect(send).not.toHaveBeenCalled();
  });

  it.each([
    ["Yes", true],
    ["No", false],
  ] as const)("sends %s once, also on a double click", async (name, value) => {
    server.question = { id: "q", type: "boolean", title: "Go on?" };
    const dismiss = vi.fn();
    render(banner(asking("boolean"), dismiss));
    await userEvent.dblClick(button(name));
    await waitFor(() => {
      expect(dismiss).toHaveBeenCalledOnce();
    });
    expect(server.answers).toEqual(answered({ state: "answered", value }));
  });

  it("loads the choices on demand and sends only one that is picked", async () => {
    const user = userEvent.setup();
    server.question = {
      id: "q",
      type: "single_select",
      title: "Which day?",
      options: [
        { id: "fri", label: "Friday" },
        { id: "sat", label: "Saturday" },
      ],
    };
    const dismiss = vi.fn();
    render(banner(asking("choice"), dismiss));
    await user.click(button("Choose an answer"));
    const friday = await screen.findByRole("button", { name: "Friday" });
    expect(screen.getByRole("group", { name: "Choices" })).toHaveFocus();
    // The rest of a double click on what stood there before.
    fireEvent.click(friday, { detail: 2 });
    await user.keyboard("{Escape}");
    expect(button("Choose an answer")).toHaveFocus();
    expect(server.answers).toEqual([]);

    await user.click(button("Choose an answer"));
    await user.click(await screen.findByRole("button", { name: "Saturday" }));
    await waitFor(() => {
      expect(dismiss).toHaveBeenCalledOnce();
    });
    expect(server.answers).toEqual(
      answered({ state: "answered", option: "sat" }),
    );
  });

  it("says so when the question was closed meanwhile", async () => {
    render(banner(asking("choice")));
    await userEvent.click(button("Choose an answer"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This question is already closed.",
    );
    expect(button("Choose an answer")).toHaveFocus();
  });
});

describe("an alert that is replaced or outlives its pairing", () => {
  it("never carries a draft over, nor dismisses the newer alert", async () => {
    const user = userEvent.setup();
    const open = closeGate();
    const [older, newer] = [vi.fn(), vi.fn()];
    const view = render(banner(REPLY, older));
    await user.click(button("Reply"));
    await user.keyboard("For Research{Enter}");
    // One that reads the same is still another alert.
    view.rerender(banner({ ...REPLY }, newer));
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    await user.click(button("Reply"));
    expect(screen.getByRole("textbox")).toHaveValue("");
    await user.keyboard("Newer");
    open();
    await waitFor(() => {
      expect(send).toHaveBeenCalledExactlyOnceWith(21n, "For Research");
    });
    expect(newer).not.toHaveBeenCalled();
    expect(screen.getByRole("textbox")).toHaveValue("Newer");
  });

  it("sends nothing over another pairing that began meanwhile", async () => {
    const user = userEvent.setup();
    const open = closeGate();
    let current = KEY;
    render(banner(REPLY, vi.fn(), (key) => key === current));
    await user.click(button("Reply"));
    await user.keyboard("Private{Enter}");
    current = "another-fake-pairing";
    open();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /Nothing was sent/,
    );
    expect(send).not.toHaveBeenCalled();
  });
});
