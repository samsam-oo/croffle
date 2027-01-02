import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, onTestFinished, vi } from "vitest";

import { PNG } from "../../../test/socket";
import { RpcMethod } from "../../../generated/croffle/v1/rpc_pb";
import * as domainRpc from "../../connection/domainRpc";
import { QuestionInput } from "./QuestionInput";
import type { Answer, Option, Presentation, Question } from "./types";

const KEY = "ab".repeat(32);
const ABC: readonly Option[] = [
  { id: "a", label: "Apple" },
  { id: "b", label: "Banana" },
  { id: "c", label: "Cherry" },
];

/** Shows the input as the card does, and returns what it reported. */
function show(
  question: Omit<Question, "id" | "title">,
  {
    answer: first,
    presentation = "form",
    screenshot,
  }: {
    readonly answer?: Answer;
    readonly presentation?: Presentation;
    readonly screenshot?: string;
  } = {},
) {
  const onChange = vi.fn<(answer: Answer | undefined) => void>();
  function Card() {
    const [answer, setAnswer] = useState(first);
    return (
      <QuestionInput
        question={{ id: "q", title: "Pick", ...question }}
        answer={answer}
        onChange={(next) => {
          onChange(next);
          setAnswer(next);
        }}
        deviceKey={KEY}
        screenshot={screenshot}
        presentation={presentation}
      />
    );
  }
  render(<Card />);
  return onChange;
}

const answered = (value: string | number | boolean) => ({
  state: "answered",
  value,
});

describe("choices", () => {
  it("picks one with a press or the arrow keys, and marks the recommended", async () => {
    const user = userEvent.setup();
    const onChange = show({
      type: "single_select",
      options: ABC,
      recommended: "b",
    });
    const banana = screen.getByRole("radio", { name: "Banana" });
    expect(banana).toHaveAccessibleDescription("Recommended");
    expect(banana).not.toBeChecked();
    await user.click(banana);
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      option: "b",
    });
    await user.keyboard("{ArrowDown}");
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      option: "c",
    });
  });

  it("keeps several picks in the order offered, and none as no answer", async () => {
    const user = userEvent.setup();
    const onChange = show({
      type: "multi_select",
      options: ABC,
      validation: { min_selected: 1, max_selected: 2 },
    });
    expect(screen.getByText("Choose up to 2.")).toBeVisible();
    await user.click(screen.getByRole("checkbox", { name: "Cherry" }));
    await user.click(screen.getByRole("checkbox", { name: "Apple" }));
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      options: ["a", "c"],
    });
    await user.click(screen.getByRole("checkbox", { name: "Cherry" }));
    await user.click(screen.getByRole("checkbox", { name: "Apple" }));
    expect(onChange).toHaveBeenLastCalledWith(undefined);
  });

  it("answers No with false", async () => {
    const user = userEvent.setup();
    const onChange = show({ type: "boolean" });
    await user.click(screen.getByRole("radio", { name: "No" }));
    expect(onChange).toHaveBeenLastCalledWith(answered(false));
    expect(screen.getByRole("radio", { name: "No" })).toBeChecked();
  });

  it("searches a long list without losing what is picked", async () => {
    const user = userEvent.setup();
    show({
      type: "entity_select",
      entity: "node",
      options: Array.from({ length: 30 }, (_, index) => ({
        id: String(index + 1),
        label: `Node ${String(index + 1)}`,
        description: index === 6 ? "Offline" : "Online",
      })),
    });
    await user.click(screen.getByRole("radio", { name: "Node 1" }));
    const search = screen.getByRole("searchbox", { name: "Search options" });
    await user.type(search, "offline");
    const names = () =>
      screen
        .getAllByRole<HTMLInputElement>("radio")
        .map((radio) => radio.value);
    expect(names()).toEqual(["1", "7"]);
    await user.type(search, "x");
    expect(screen.getByRole("status")).toHaveTextContent("No option matches.");
    expect(names()).toEqual(["1"]);
  });

  it.each([
    ["cards", false],
    ["a table", true],
  ])("describes each option in %s by every compared row", (_, wide) => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      media,
      matches: wide,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    show(
      {
        type: "single_select",
        options: [
          { id: "a", label: "Basic", details: { Price: "$5" } },
          { id: "b", label: "Pro", details: { constructor: "Yes" } },
        ],
      },
      { presentation: "comparison" },
    );
    expect(
      screen.getByRole("radio", { name: "Basic" }),
    ).toHaveAccessibleDescription(/Price\s*\$5\s*constructor\s*Not given/u);
    expect(
      screen.getByRole("radio", { name: "Pro" }),
    ).toHaveAccessibleDescription(/Price\s*Not given\s*constructor\s*Yes/u);
    expect(screen.queryAllByRole("table")).toHaveLength(wide ? 1 : 0);
  });

  it("compares in a table where there is room", () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      media,
      matches: media === "(min-width: 40rem)",
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    show(
      {
        type: "single_select",
        options: [
          { id: "a", label: "Basic", details: { Price: "$5" } },
          { id: "b", label: "Pro", details: { Price: "$9" } },
        ],
      },
      { presentation: "comparison" },
    );
    expect(
      within(screen.getByRole("row", { name: /^Price/u }))
        .getAllByRole("cell")
        .map((cell) => cell.textContent),
    ).toEqual(["$5", "$9"]);
    expect(screen.getAllByRole("radio")).toHaveLength(2);
  });

  it("retries bounded raw picture RPCs without exposing the device key", async () => {
    const user = userEvent.setup();
    let loads = 0;
    const fetched = vi.spyOn(domainRpc, "invoke").mockImplementation(() => {
      loads += 1;
      return Promise.resolve({
        status: loads > 2 ? 200 : 404,
        bytes: loads > 2 ? Uint8Array.from(PNG) : new Uint8Array(),
        mime: "image/png",
        raw: "",
        etag: "",
        browser: false,
      });
    });
    onTestFinished(() => {
      fetched.mockRestore();
    });
    const onChange = show({
      type: "image_select",
      image_cursor: "42",
      options: [
        { id: "a", label: "Logo A", image: 0 },
        { id: "b", label: "Logo B", image: 1 },
      ],
    });
    await user.click(
      await screen.findByRole("button", { name: "Retry picture of Logo A" }),
    );
    const enlarge = await screen.findByRole("button", {
      name: "Open picture of Logo A larger",
    });
    await user.click(enlarge);
    await user.click(
      within(
        screen.getByRole("dialog", { name: "picture of Logo A" }),
      ).getByRole("img", { name: "picture of Logo A" }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(enlarge).toHaveFocus();
    expect(
      fetched.mock.calls.map(([key, method, options]) => [
        key,
        method,
        options?.target,
        options?.index,
      ]),
    ).toEqual([
      [KEY, RpcMethod.IMAGE_DOWNLOAD, 42n, 0],
      [KEY, RpcMethod.IMAGE_DOWNLOAD, 42n, 1],
      [KEY, RpcMethod.IMAGE_DOWNLOAD, 42n, 0],
    ]);
    expect(document.body.innerHTML).not.toContain(KEY);
    // A picture's own buttons and its larger view do not pick it.
    expect(onChange).not.toHaveBeenCalled();
    await user.click(screen.getByRole("radio", { name: "Logo B" }));
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      option: "b",
    });
  });

  it("loads each option's picture from its own message and picks it from the larger view", async () => {
    const asked: string[] = [];
    vi.stubGlobal("fetch", (path: string) => {
      asked.push(path);
      return Promise.resolve(
        new Response(Uint8Array.from([...PNG, asked.length]), {
          headers: { "Content-Type": "image/png" },
        }),
      );
    });
    const user = userEvent.setup();
    const onChange = show({
      type: "multi_select",
      options: [
        { id: "a", label: "Grid", image: 2, image_cursor: "42" },
        { id: "b", label: "Words only" },
        { id: "c", label: "Rows", image: 0, image_cursor: "57" },
      ],
    });
    const grid = await screen.findByRole("button", {
      name: "Open picture of Grid larger",
    });
    expect(asked).toEqual(["/api/chat/images/42/2", "/api/chat/images/57/0"]);
    expect(screen.queryByRole("button", { name: /Words only/u })).toBeNull();
    await user.click(grid);
    await user.keyboard("{ArrowRight}");
    const view = within(
      screen.getByRole("dialog", { name: "picture of Rows" }),
    );
    expect(view.getByText("2/2")).toBeVisible();
    await user.click(view.getByRole("button", { name: "Choose this one" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(onChange).toHaveBeenCalledExactlyOnceWith({
      state: "answered",
      options: ["c"],
    });
    expect(
      screen.getByRole("button", { name: "Open picture of Rows larger" }),
    ).toHaveFocus();
  });

  it("shows the bot's screenshot beside its options, or says there is none", () => {
    const question = {
      type: "single_select",
      screen: true,
      options: ABC,
    } as const;
    show(question, { screenshot: "data:image/png;base64,AA==" });
    expect(
      screen.getByRole("img", { name: "Latest screenshot from the bot" }),
    ).toHaveAttribute("src", "data:image/png;base64,AA==");
    show(question);
    expect(screen.getByText(/^No recent screenshot/u)).toBeVisible();
  });
});

describe("fields", () => {
  it.each(["text", "textarea"] as const)(
    "keeps Enter, Shift+Enter and pasted line breaks in a %s answer",
    async (type) => {
      const user = userEvent.setup();
      const onChange = show({ type });
      const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
        name: "Pick",
      });
      expect(field.tagName).toBe("TEXTAREA");
      await user.type(field, "가{Enter}다음{Shift>}{Enter}{/Shift}👍");
      expect(field.value).toBe("가\n다음\n👍");
      expect(onChange).toHaveBeenLastCalledWith(answered("가\n다음\n👍"));
      fireEvent.change(field, { target: { value: " first\n\nnext\n" } });
      expect(onChange).toHaveBeenLastCalledWith(answered(" first\n\nnext\n"));
    },
  );

  it.each([
    ["text", 1],
    ["textarea", 3],
  ] as const)("grows a %s answer and shrinks when cleared", (type, min) => {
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
      show({ type });
      const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
        name: "Pick",
      });
      expect(field.rows).toBe(min);
      fireEvent.change(field, { target: { value: "one\ntwo\nthree\nfour" } });
      expect(field.rows).toBe(4);
      fireEvent.change(field, { target: { value: "" } });
      expect(field.rows).toBe(min);
    } finally {
      style.remove();
    }
  });

  it("keeps locations single-line", () => {
    const onChange = show({ type: "location" });
    const field = screen.getByRole("textbox", { name: "Pick" });
    expect(field.tagName).toBe("INPUT");
    fireEvent.change(field, { target: { value: "Seoul\nStation" } });
    expect(onChange).toHaveBeenLastCalledWith(answered("SeoulStation"));
  });

  it("keeps a number as typed and hands on what is out of bounds", () => {
    const onChange = show({
      type: "number",
      unit: "kg",
      validation: { min: 1, max: 10 },
    });
    const field = screen.getByRole<HTMLInputElement>("spinbutton", {
      name: "Pick",
    });
    expect(field).toHaveAccessibleDescription("kg From 1 to 10 kg");
    fireEvent.change(field, { target: { value: "12.50" } });
    expect(onChange).toHaveBeenLastCalledWith(answered(12.5));
    expect(field.value).toBe("12.50");
    fireEvent.change(field, { target: { value: "" } });
    expect(onChange).toHaveBeenLastCalledWith(undefined);
  });

  it("takes zero as an answer", async () => {
    const user = userEvent.setup();
    const onChange = show({ type: "number" });
    await user.type(screen.getByRole("spinbutton"), "0");
    expect(onChange).toHaveBeenLastCalledWith(answered(0));
  });

  it("has no slider answer until it is moved or confirmed", async () => {
    const user = userEvent.setup();
    const onChange = show({
      type: "slider",
      unit: "%",
      validation: { min: 0, max: 1, step: 0.1 },
    });
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.getByText("Not set")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Use 0.5 %" }));
    expect(onChange).toHaveBeenLastCalledWith(answered(0.5));
    const slider = screen.getByRole("slider", { name: "Pick" });
    expect(slider).toHaveFocus();
    fireEvent.change(slider, { target: { value: "0.7" } });
    expect(onChange).toHaveBeenLastCalledWith(answered(0.7));
    expect(slider).toHaveAttribute("aria-valuetext", "0.7 %");
  });

  it.each([
    ["date", "2026-02-28"],
    ["time", "09:30"],
    ["datetime", "2026-02-28T09:30"],
  ] as const)("hands on a %s without a time zone", (type, value) => {
    const onChange = show({ type });
    fireEvent.change(screen.getByLabelText("Pick"), { target: { value } });
    expect(onChange).toHaveBeenLastCalledWith(answered(value));
  });

  it("hands on a date range half filled in, and none once cleared", () => {
    const onChange = show({ type: "date_range" });
    const start = screen.getByLabelText("Start");
    fireEvent.change(start, { target: { value: "2026-03-01" } });
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      value: { start: "2026-03-01", end: "" },
    });
    expect(screen.getByLabelText("End")).toHaveAttribute("min", "2026-03-01");
    fireEvent.change(start, { target: { value: "" } });
    expect(onChange).toHaveBeenLastCalledWith(undefined);
  });

  it("completes a typed color to the form the engine takes", async () => {
    const user = userEvent.setup();
    const onChange = show({ type: "color" });
    await user.type(screen.getByRole("textbox", { name: "Pick" }), "FFAA00");
    expect(onChange).toHaveBeenLastCalledWith(
      answered(["#", "ffaa00"].join("")),
    );
    expect(screen.getByLabelText("Pick a color: Pick")).toHaveValue(
      ["#", "ffaa00"].join(""),
    );
  });
});

describe("ranking", () => {
  const labels = () =>
    within(screen.getByRole("list", { name: "Pick" }))
      .getAllByRole("listitem")
      .map((row) => /Apple|Banana|Cherry/u.exec(row.textContent)?.[0]);

  it("is no answer until the order is confirmed", async () => {
    const user = userEvent.setup();
    const onChange = show({ type: "ranking", options: ABC });
    expect(onChange).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Use this order" }));
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      options: ["a", "b", "c"],
    });
    expect(screen.getByRole("list", { name: "Pick" })).toHaveFocus();
  });

  it("moves an option by keyboard and keeps the focus on it at the end", async () => {
    const user = userEvent.setup();
    const onChange = show({ type: "ranking", options: ABC });
    act(() => {
      screen.getByRole("button", { name: "Move Banana up" }).focus();
    });
    await user.keyboard("{Enter}");
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      options: ["b", "a", "c"],
    });
    expect(
      screen.getByRole("button", { name: "Move Banana down" }),
    ).toHaveFocus();
    expect(screen.getByRole("status")).toHaveTextContent(
      "Banana is now 1 of 3.",
    );
  });

  it("follows a dragged handle, and drops nothing when it is cancelled", () => {
    HTMLElement.prototype.setPointerCapture = () => undefined;
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        const row = this.closest("li");
        const index =
          row === null
            ? 0
            : Array.from(row.parentElement?.children ?? []).indexOf(row);
        return new DOMRect(0, index * 40, 100, 40);
      },
    );
    const onChange = show({ type: "ranking", options: ABC });
    const grip = screen.getAllByTitle("Drag to reorder")[0];
    if (grip === undefined) {
      throw new Error("no handle");
    }
    fireEvent.pointerDown(grip, { button: 0, clientY: 20 });
    fireEvent.pointerMove(grip, { clientY: 110 });
    expect(labels()).toEqual(["Banana", "Cherry", "Apple"]);
    fireEvent.pointerCancel(grip);
    expect(labels()).toEqual(["Apple", "Banana", "Cherry"]);
    expect(onChange).not.toHaveBeenCalled();

    fireEvent.pointerDown(grip, { button: 0, clientY: 20 });
    fireEvent.pointerMove(grip, { clientY: 70 });
    fireEvent.pointerUp(grip);
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      options: ["b", "a", "c"],
    });
  });
});

describe("file", () => {
  const field = () => screen.getByLabelText<HTMLInputElement>("Pick");

  it("answers with the text of a file, shown before it is sent", async () => {
    const user = userEvent.setup();
    const onChange = show({ type: "file" });
    await user.upload(field(), new File(["a,b\n1,2\n"], "data.csv"));
    await waitFor(() => {
      expect(onChange).toHaveBeenLastCalledWith({
        state: "answered",
        value: { name: "data.csv", content: "a,b\n1,2\n" },
      });
    });
    expect(
      screen.getByLabelText("Text the bot gets", { selector: "pre" }),
    ).toHaveTextContent("a,b 1,2");
    await user.click(screen.getByRole("button", { name: "Remove data.csv" }));
    expect(onChange).toHaveBeenLastCalledWith(undefined);
    expect(screen.getByRole("button", { name: "Choose file" })).toHaveFocus();
  });

  it("replaces the earlier file with a refused one, which has no content", async () => {
    const user = userEvent.setup();
    const onChange = show(
      { type: "file" },
      {
        answer: { state: "answered", value: { name: "a.txt", content: "a" } },
      },
    );
    await user.upload(field(), new File(["a\0"], "b.bin"));
    expect(await screen.findByRole("alert")).toHaveTextContent(/only text/iu);
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      value: { name: "b.bin", content: "" },
    });
    expect(screen.queryByText("a.txt")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Remove b.bin" }));
    expect(onChange).toHaveBeenLastCalledWith(undefined);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("ignores a file still being read once another is chosen", async () => {
    const onChange = show({ type: "file" });
    let finish: (bytes: ArrayBuffer) => void = () => undefined;
    const slow = new File(["slow"], "slow.txt");
    slow.arrayBuffer = () =>
      new Promise((resolve) => {
        finish = resolve;
      });
    fireEvent.change(field(), { target: { files: [slow] } });
    fireEvent.change(field(), {
      target: { files: [new File(["quick"], "quick.txt")] },
    });
    await screen.findByText("1 KB of text");
    await act(async () => {
      finish(Uint8Array.from([115]).buffer);
      await Promise.resolve();
    });
    expect(screen.getByText("quick.txt")).toBeVisible();
    expect(onChange).toHaveBeenLastCalledWith({
      state: "answered",
      value: { name: "quick.txt", content: "quick" },
    });
  });
});
