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

import { PNG } from "../../../test/socket";
import { AskCard } from "./AskCard";
import type { Prompt, Question, Submission } from "./types";

const REQUEST_ID = "0a".repeat(16);

function ask(prompt: Prompt) {
  const onSubmit = vi.fn<(submission: Submission) => Promise<void>>(() =>
    Promise.resolve(),
  );
  const onOpenBrowser = vi.fn();
  render(
    <AskCard
      request={{
        request_id: REQUEST_ID,
        session_id: "10",
        bot_id: "1",
        turn: "20",
        expires_at_ms: Date.now() + 15 * 60_000,
        prompt,
      }}
      botName="Scout"
      deviceKey="test-key"
      onSubmit={onSubmit}
      onOpenBrowser={onOpenBrowser}
    />,
  );
  return { onSubmit, onOpenBrowser, user: userEvent.setup() };
}

const button = (name: string) => screen.getByRole("button", { name });
const group = (name: string) =>
  within(screen.getByRole("group", { name: new RegExp(`^${name}`, "u") }));
const radio = (name: string) =>
  screen.getByRole("radio", { name: new RegExp(`^${name}`, "u") });

const color: Question = {
  id: "color",
  type: "single_select",
  title: "Which color?",
  options: [
    { id: "red", label: "Red" },
    { id: "blue", label: "Blue" },
  ],
};
const note: Question = { id: "note", type: "text", title: "Any note?" };

it("holds back an optional file until it is read, instead of skipping it", async () => {
  const { onSubmit, user } = ask({
    title: "Data",
    questions: [
      { id: "data", type: "file", title: "Which file?", required: false },
    ],
  });
  let finish: (bytes: ArrayBuffer) => void = () => undefined;
  const slow = new File(["a"], "slow.txt");
  slow.arrayBuffer = () =>
    new Promise((resolve) => {
      finish = resolve;
    });
  fireEvent.change(
    screen.getByLabelText("Which file?", { selector: "input" }),
    {
      target: { files: [slow] },
    },
  );
  await user.click(button("Send answer"));
  expect(onSubmit).not.toHaveBeenCalled();
  expect(screen.getByText(/^This file is not ready/u)).toBeInTheDocument();

  await act(async () => {
    finish(Uint8Array.from([97]).buffer);
    await Promise.resolve();
  });
  await screen.findByText("1 KB of text");
  await user.click(button("Send answer"));
  expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
    request_id: REQUEST_ID,
    status: "answered",
    answers: {
      data: { state: "answered", value: { name: "slow.txt", content: "a" } },
    },
  });
});

describe("a step in the bot's browser", () => {
  const step: Question = {
    id: "step",
    type: "single_select",
    title: "Solve the CAPTCHA",
    options: [
      { id: "done", label: "Done" },
      { id: "skip", label: "Skip" },
    ],
    take_control: true,
  };

  it("opens the browser above the options and answers nothing", async () => {
    const { onSubmit, onOpenBrowser, user } = ask({
      title: "Sign in",
      presentation: "quick_reply",
      questions: [step],
    });
    const open = button("Open browser");
    expect(
      open.compareDocumentPosition(radio("Done")) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).not.toBe(0);
    await user.click(open);
    expect(onOpenBrowser).toHaveBeenCalledOnce();
    expect(onSubmit).not.toHaveBeenCalled();
    expect(radio("Done")).not.toBeChecked();

    // Still there to answer, and only when the user sends it.
    await user.click(radio("Done"));
    expect(onSubmit).not.toHaveBeenCalled();
    await user.click(button("Send answer"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: { step: { state: "answered", option: "done" } },
    });
  });

  it("is offered only by a question that asks for it", () => {
    ask({ title: "Setup", questions: [color, { ...color, id: "other" }] });
    expect(
      screen.queryByRole("button", { name: "Open browser" }),
    ).not.toBeInTheDocument();
  });
});

describe("a quick reply", () => {
  const prompt: Prompt = {
    title: "Which color?",
    presentation: "quick_reply",
    questions: [{ ...color, allow_other: true, default: "red" }],
  };

  it("sends the selected option with one tap", async () => {
    const { onSubmit, user } = ask(prompt);
    expect(
      screen.queryByRole("button", { name: "Send answer" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    await user.click(button("Blue"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: { color: { state: "answered", option: "blue" } },
    });
    expect(await screen.findByText("Answer sent")).toBeInTheDocument();
    expect(button("Blue")).toBeDisabled();
  });

  it("takes the user's own words, but not empty ones", async () => {
    const { onSubmit, user } = ask(prompt);
    await user.click(button("Something else"));
    await user.click(button("Send answer"));
    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByText(/Write your answer/u)).toBeInTheDocument();

    const field = screen.getByRole("textbox", { name: "Your own answer" });
    await user.type(field, " Green{Enter}다음{Shift>}{Enter}{/Shift}👍 ");
    expect(onSubmit).not.toHaveBeenCalled();
    expect(field).toHaveValue(" Green\n다음\n👍 ");
    expect(screen.getByText("Enter for a new line")).toBeVisible();
    await user.click(button("Send answer"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: { color: { state: "answered", other: " Green\n다음\n👍 " } },
    });
  });
});

describe("a form", () => {
  it.each(["text", "textarea"] as const)(
    "sends multiline %s unchanged only from the arrow, not Enter or Shift+Enter",
    async (type) => {
      const { onSubmit, user } = ask({
        title: "Notes",
        questions: [{ ...note, type }],
      });
      const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
        name: "Any note?",
      });
      await user.type(
        field,
        " first{Enter}다음{Shift>}{Enter}{/Shift}👍 {Enter}",
      );
      expect(onSubmit).not.toHaveBeenCalled();
      expect(field).toHaveValue(" first\n다음\n👍 \n");
      expect(screen.getByText("Enter for a new line")).toBeVisible();
      await user.click(button("Send answer"));
      expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
        request_id: REQUEST_ID,
        status: "answered",
        answers: {
          note: { state: "answered", value: " first\n다음\n👍 \n" },
        },
      });
    },
  );

  it("blocks implicit submission from a single-line field in a mixed form", async () => {
    const { onSubmit, user } = ask({
      title: "Notes and place",
      questions: [note, { id: "place", type: "location", title: "Where?" }],
    });
    await user.type(
      screen.getByRole("textbox", { name: "Any note?" }),
      "first{Enter}next",
    );
    const place = screen.getByRole<HTMLInputElement>("textbox", {
      name: "Where?",
    });
    await user.type(place, "Seoul{Enter}");
    const form = place.form;
    if (form === null) throw new Error("The question has no form.");
    fireEvent.submit(form);
    expect(onSubmit).not.toHaveBeenCalled();
    await user.click(button("Send answers"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: {
        note: { state: "answered", value: "first\nnext" },
        place: { state: "answered", value: "Seoul" },
      },
    });
  });

  it.each(["text", "textarea", "other", "quick other"] as const)(
    "keeps IME confirmation and virtual Enter native in a %s answer",
    async (type) => {
      const other = type === "other" || type === "quick other";
      const { onSubmit, user } = ask({
        title: "Notes",
        ...(type === "quick other" ? { presentation: "quick_reply" } : {}),
        questions: [
          other ? { ...color, allow_other: true } : { ...note, type },
        ],
      });
      if (other) await user.click(button("Something else"));
      const field = screen.getByRole("textbox", {
        name: other ? "Your own answer" : "Any note?",
      });
      fireEvent.compositionStart(field);
      fireEvent.change(field, { target: { value: "한" } });
      expect(
        fireEvent.keyDown(field, {
          key: "Enter",
          code: "Enter",
          isComposing: true,
        }),
      ).toBe(true);
      fireEvent.compositionEnd(field, { data: "한" });
      for (const key of [
        { code: "Enter" },
        { code: "Enter", keyCode: 229 },
        { code: "", keyCode: 13 },
        { code: "NumpadEnter" },
      ]) {
        expect(fireEvent.keyDown(field, { key: "Enter", ...key })).toBe(true);
      }
      fireEvent.change(field, { target: { value: " 한\n\n다음 👍\n" } });
      expect(onSubmit).not.toHaveBeenCalled();
      expect(field).toHaveValue(" 한\n\n다음 👍\n");
      await user.click(button("Send answer"));
      expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
        request_id: REQUEST_ID,
        status: "answered",
        answers: other
          ? { color: { state: "answered", other: " 한\n\n다음 👍\n" } }
          : { note: { state: "answered", value: " 한\n\n다음 👍\n" } },
      });
    },
  );

  it("validates a multiline text limit without truncating the draft", async () => {
    const { onSubmit, user } = ask({
      title: "Notes",
      questions: [{ ...note, validation: { min_length: 3, max_length: 3 } }],
    });
    const field = screen.getByRole("textbox", { name: "Any note?" });
    fireEvent.change(field, { target: { value: "가\n👍나" } });
    await user.click(button("Send answer"));
    expect(onSubmit).not.toHaveBeenCalled();
    expect(field).toHaveValue("가\n👍나");
    expect(screen.getByText(/Enter at most 3/u)).toBeInTheDocument();
    fireEvent.change(field, { target: { value: "가\n👍" } });
    await user.click(button("Send answer"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: { note: { state: "answered", value: "가\n👍" } },
    });
  });

  it("grows a free answer and validates code points without losing its lines", async () => {
    vi.spyOn(CSS, "supports").mockReturnValue(false);
    const style = document.createElement("style");
    style.textContent =
      "textarea { line-height: 20px; padding-top: 8px; padding-bottom: 8px; }";
    document.head.append(style);
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(
      function (this: Element) {
        return this instanceof HTMLTextAreaElement
          ? 16 + 20 * Math.max(this.rows, this.value.split("\n").length)
          : 0;
      },
    );
    try {
      const { onSubmit, user } = ask({
        title: "Paint",
        questions: [{ ...color, allow_other: true }],
      });
      await user.click(button("Something else"));
      const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
        name: "Your own answer",
      });
      await user.type(field, "one{Enter}two{Shift>}{Enter}{/Shift}three");
      expect(onSubmit).not.toHaveBeenCalled();
      expect(field.rows).toBe(3);
      const full = `${"👍".repeat(498)}\n가`;
      fireEvent.change(field, { target: { value: `${full}나` } });
      await user.click(button("Send answer"));
      expect(onSubmit).not.toHaveBeenCalled();
      expect(field).toHaveValue(`${full}나`);
      expect(screen.getByText(/Enter at most 500/u)).toBeInTheDocument();
      fireEvent.change(field, { target: { value: full } });
      await user.click(button("Send answer"));
      expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
        request_id: REQUEST_ID,
        status: "answered",
        answers: { color: { state: "answered", other: full } },
      });
    } finally {
      style.remove();
    }
  });

  it("sends no answer of a question that is hidden again", async () => {
    const { onSubmit, user } = ask({
      title: "Paint",
      questions: [
        color,
        { ...note, visible_when: { question: "color", equals: "red" } },
      ],
    });
    await user.click(radio("Red"));
    await user.type(group("Any note").getByRole("textbox"), "Two coats");
    await user.click(radio("Blue"));
    expect(
      screen.queryByRole("group", { name: /^Any note/u }),
    ).not.toBeInTheDocument();
    await user.click(button("Send answers"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: { color: { state: "answered", option: "blue" } },
    });
  });

  it("leads to the first question without an answer and sends an optional one as skipped", async () => {
    const { onSubmit, user } = ask({
      title: "Paint",
      questions: [{ ...note, required: false }, color],
    });
    await user.click(button("Send answers"));
    expect(onSubmit).not.toHaveBeenCalled();
    const missing = screen.getByRole("group", { name: /^Which color/u });
    expect(missing).toHaveFocus();
    expect(missing).toHaveAccessibleDescription(/Choose an answer/u);

    await user.click(radio("Red"));
    await user.click(button("Send answers"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({
        answers: {
          note: { state: "skipped" },
          color: { state: "answered", option: "red" },
        },
      }),
    );
  });

  it("lets the bot decide, and comes back to the answer given before", async () => {
    const { onSubmit, user } = ask({
      title: "Paint",
      questions: [{ ...color, allow_delegate: true, default: "blue" }],
    });
    expect(radio("Blue")).toBeChecked();
    await user.click(button("Let Scout decide"));
    expect(screen.queryByRole("radio")).not.toBeInTheDocument();
    await user.click(button("Let Scout decide"));
    expect(radio("Blue")).toBeChecked();

    await user.click(button("Let Scout decide"));
    await user.click(button("Send answer"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: { color: { state: "delegated" } },
    });
  });

  it("sends both answers without asking which to remember", async () => {
    const { onSubmit, user } = ask({
      title: "Paint",
      questions: [color, note],
    });
    await user.click(radio("Red"));
    await user.type(group("Any note").getByRole("textbox"), "Matte");
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    await user.click(button("Send answers"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: {
        color: { state: "answered", option: "red" },
        note: { state: "answered", value: "Matte" },
      },
    });
  });

  it("keeps the answers when sending fails, to try again", async () => {
    const { onSubmit, user } = ask({ title: "Paint", questions: [color] });
    onSubmit.mockRejectedValueOnce(new Error("The engine is out of reach."));
    await user.click(radio("Red"));
    await user.click(button("Send answer"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The engine is out of reach.",
    );
    expect(radio("Red")).toBeChecked();
    await user.click(button("Send answer"));
    expect(await screen.findByText("Answer sent")).toBeInTheDocument();
    expect(onSubmit).toHaveBeenCalledTimes(2);
  });

  it("closes without an answer, whatever was filled in", async () => {
    const { onSubmit, user } = ask({
      title: "Paint",
      questions: [{ ...color, default: "red" }],
    });
    await user.click(button("Don't answer"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "cancelled",
    });
  });
});

describe("a wizard", () => {
  it("keeps multiline answers on Next and sends them only with the final arrow", async () => {
    const { onSubmit, user } = ask({
      title: "Paint",
      presentation: "wizard",
      questions: [note, color],
    });
    await user.type(
      screen.getByRole("textbox", { name: "Any note?" }),
      " first{Enter}다음{Shift>}{Enter}{/Shift}👍 ",
    );
    expect(screen.getByText("Question 1 of 2")).toBeVisible();
    expect(onSubmit).not.toHaveBeenCalled();
    await user.click(button("Next"));
    expect(screen.getByText("Question 2 of 2")).toBeVisible();
    await user.click(radio("Red"));
    expect(onSubmit).not.toHaveBeenCalled();
    await user.click(button("Send answers"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: {
        note: { state: "answered", value: " first\n다음\n👍 " },
        color: { state: "answered", option: "red" },
      },
    });
  });

  it("goes on only from a valid answer and keeps answers on the way back", async () => {
    const { onSubmit, user } = ask({
      title: "Paint",
      presentation: "wizard",
      questions: [
        color,
        { ...note, visible_when: { question: "color", equals: "red" } },
      ],
    });
    expect(button("Send answers")).toBeInTheDocument();
    await user.click(radio("Red"));
    expect(screen.getByText("Question 1 of 2")).toBeInTheDocument();
    await user.click(button("Next"));
    await waitFor(() => {
      expect(screen.getByRole("group", { name: /^Any note/u })).toHaveFocus();
    });
    expect(screen.queryByRole("radio")).not.toBeInTheDocument();

    await user.click(button("Send answers"));
    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByText("Answer this question.")).toBeInTheDocument();

    await user.type(group("Any note").getByRole("textbox"), "Matte");
    await user.click(button("Back"));
    expect(radio("Red")).toBeChecked();
    await user.click(button("Next"));
    expect(group("Any note").getByRole("textbox")).toHaveValue("Matte");
    await user.click(button("Send answers"));
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: {
        color: { state: "answered", option: "red" },
        note: { state: "answered", value: "Matte" },
      },
    });
  });

  it("does not go on from a question without an answer", async () => {
    const { user } = ask({
      title: "Paint",
      presentation: "wizard",
      questions: [color, note],
    });
    await user.click(button("Next"));
    expect(screen.getByText("Question 1 of 2")).toBeInTheDocument();
    expect(screen.getByRole("group", { name: /^Which color/u })).toHaveFocus();
  });
});

it("shows pictures below the question, and keeps options with pictures out of the quick reply", async () => {
  const asked: string[] = [];
  vi.stubGlobal("fetch", (path: string) => {
    asked.push(path);
    return Promise.resolve(
      asked.length === 1
        ? Response.json({ error: "not_found" }, { status: 404 })
        : new Response(Uint8Array.from(PNG), {
            headers: { "Content-Type": "image/png" },
          }),
    );
  });
  const { onSubmit, user } = ask({
    title: "Which color?",
    presentation: "quick_reply",
    questions: [
      {
        ...color,
        images: [{ image: 1, image_cursor: "42" }],
        options: [
          { id: "red", label: "Red", image: 0, image_cursor: "42" },
          { id: "blue", label: "Blue" },
        ],
      },
    ],
  });
  // A failed picture neither hides the question nor keeps it from an answer.
  await user.click(
    await screen.findByRole("button", { name: "Retry image 1" }),
  );
  await user.click(await screen.findByRole("button", { name: "Open image 1" }));
  expect(screen.getByRole("dialog")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Choose this one" })).toBeNull();
  await user.keyboard("{Escape}");
  expect(asked.filter((path) => path.endsWith("/42/1"))).toHaveLength(2);

  await user.click(radio("Red"));
  expect(onSubmit).not.toHaveBeenCalled();
  await user.click(button("Send answer"));
  expect(onSubmit).toHaveBeenCalledOnce();
});
