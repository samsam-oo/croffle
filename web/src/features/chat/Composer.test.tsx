import { createRef } from "react";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { Bot, Engine, ModelOverride } from "../connection";
import { Button } from "../../ui";
import { Composer, type ComposerHandle } from "./Composer";
import { participantsOf, type Participant } from "./mention";

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };
const scout: Participant = { id: 1, name: "Scout", label: "Scout" };
const ada: Participant = { id: 2, name: "Ada", label: "Ada" };
const ann: Participant = { id: 3, name: "Ann", label: "Ann" };

function engineWith(overrides: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots: [bot],
    nodes: [],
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
    ...overrides,
  };
}

function setup(turn = 0n) {
  const engine = engineWith();
  const ref = createRef<ComposerHandle>();
  render(<Composer ref={ref} engine={engine} bot={bot} turn={turn} />);
  const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
    name: "Message",
  });
  return { engine, ref, field, user: userEvent.setup() };
}

function toolbar(): HTMLElement | null {
  return screen.queryByRole("toolbar", { name: "Formatting" });
}

function tool(name: string): HTMLElement {
  return within(screen.getByRole("toolbar", { name: "Formatting" })).getByRole(
    "button",
    { name },
  );
}

/** Right-clicks the field, which opens the formatting tools. */
async function rightClick(
  user: ReturnType<typeof userEvent.setup>,
  field: HTMLTextAreaElement,
) {
  await user.pointer({ keys: "[MouseRight]", target: field });
}

/** The field's value with its selection marked by `|`. */
function marked(field: HTMLTextAreaElement): string {
  const { value, selectionStart: start, selectionEnd: end } = field;
  return start === end
    ? `${value.slice(0, start)}|${value.slice(start)}`
    : `${value.slice(0, start)}|${value.slice(start, end)}|${value.slice(end)}`;
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("Composer formatting", () => {
  it("opens every tool at a right-click, even in an empty draft beside Stop", async () => {
    const { field, user } = setup(7n);
    expect(toolbar()).toBeNull();
    await rightClick(user, field);
    for (const name of [
      "Bold",
      "Italic",
      "Strikethrough",
      "Inline code",
      "Quote",
    ]) {
      expect(tool(name)).toHaveAttribute("type", "button");
    }
    expect(tool("Bold")).toHaveAccessibleDescription("Ctrl+B");
    expect(tool("Bold")).toHaveAttribute("aria-keyshortcuts", "Control+B");
    expect(tool("Italic")).toHaveAccessibleDescription("Ctrl+I");
    expect(tool("Quote")).not.toHaveAttribute("aria-describedby");
    expect(field).toHaveFocus();
    expect(
      screen.getByRole("button", { name: "Stop the reply" }),
    ).toBeInTheDocument();
  });

  it("keeps the browser's menu on Shift+right-click and touch long-press", () => {
    const { field } = setup();
    expect(fireEvent.contextMenu(field, { shiftKey: true })).toBe(true);
    fireEvent.pointerDown(field, { pointerType: "touch" });
    expect(fireEvent.contextMenu(field)).toBe(true);
    expect(toolbar()).toBeNull();
  });

  it("keeps the selection through a right-click, formats it, and closes", async () => {
    const { engine, field, user } = setup();
    await user.type(field, "say hello now");
    field.setSelectionRange(4, 9);
    await rightClick(user, field);
    expect(marked(field)).toBe("say |hello| now");
    await user.click(tool("Bold"));
    expect(marked(field)).toBe("say **|hello|** now");
    expect(field).toHaveFocus();
    expect(toolbar()).toBeNull();
    await rightClick(user, field);
    await user.click(tool("Bold"));
    expect(marked(field)).toBe("say |hello| now");
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("lets you type between the markers of an empty selection", async () => {
    const { field, user } = setup();
    await user.click(field);
    await rightClick(user, field);
    await user.click(tool("Strikethrough"));
    expect(marked(field)).toBe("~~|~~");
    await user.keyboard("gone");
    expect(field).toHaveValue("~~gone~~");
  });

  it("quotes every selected line", async () => {
    const { field, user } = setup();
    await user.type(field, "one{Shift>}{Enter}{/Shift}two");
    field.setSelectionRange(0, field.value.length);
    await rightClick(user, field);
    await user.click(tool("Quote"));
    expect(marked(field)).toBe("|> one\n> two|");
  });

  it("closes on Escape, an edit, a press outside, or leaving the field", async () => {
    const { field, user } = setup();
    await user.type(field, "hi");
    await rightClick(user, field);
    await user.keyboard("{Escape}");
    expect(toolbar()).toBeNull();
    expect(field).toHaveFocus();
    await rightClick(user, field);
    await user.keyboard("!");
    expect(toolbar()).toBeNull();
    expect(field).toHaveValue("hi!");
    await rightClick(user, field);
    await user.click(document.body);
    expect(toolbar()).toBeNull();
    await rightClick(user, field);
    await user.tab();
    expect(toolbar()).toBeNull();
  });

  it("formats with Ctrl+B and Ctrl+I, stepping out to keep typing", async () => {
    const { field, user } = setup();
    await user.click(field);
    await user.keyboard("{Control>}b{/Control}bold{Control>}b{/Control} and ");
    await user.keyboard("{Control>}i{/Control}slanted");
    expect(field).toHaveValue("**bold** and *slanted*");
    expect(toolbar()).toBeNull();
  });

  it("uses Command on Apple systems and leaves Ctrl+B to the caret", () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0)",
    );
    const { field } = setup();
    fireEvent.contextMenu(field);
    expect(tool("Bold")).toHaveAccessibleDescription("⌘B");
    expect(tool("Bold")).toHaveAttribute("aria-keyshortcuts", "Meta+B");
    fireEvent.keyDown(field, { key: "Escape" });
    fireEvent.keyDown(field, { key: "b", code: "KeyB", ctrlKey: true });
    expect(field).toHaveValue("");
    fireEvent.keyDown(field, { key: "b", code: "KeyB", metaKey: true });
    expect(field).toHaveValue("****");
  });

  it("ignores shortcuts while an input method composes", () => {
    const { field } = setup();
    fireEvent.change(field, { target: { value: "한" } });
    field.setSelectionRange(1, 1);
    fireEvent.keyDown(field, { key: "b", ctrlKey: true, isComposing: true });
    fireEvent.keyDown(field, { key: "Process", ctrlKey: true });
    expect(field).toHaveValue("한");
  });

  it("reads the letter from the key position on a non-Latin layout", () => {
    const { field } = setup();
    field.focus();
    fireEvent.keyDown(field, { key: "ㅠ", code: "KeyB", ctrlKey: true });
    expect(field).toHaveValue("****");
  });

  it("sends the Markdown as typed", async () => {
    const { engine, field, user } = setup();
    await user.click(field);
    await user.keyboard("{Control>}b{/Control}hi{Control>}b{/Control}{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "**hi**");
    expect(field).toHaveValue("");
  });

  it("opens on Shift+F10 with focus on the tools and arrow keys between them", async () => {
    const { field, user } = setup();
    await user.type(field, "x");
    field.setSelectionRange(0, 1);
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(tool("Bold")).toHaveFocus();
    expect(screen.getByRole("tooltip")).toHaveTextContent("BoldCtrl+B");
    await user.keyboard("{ArrowLeft}");
    expect(tool("Quote")).toHaveFocus();
    expect(screen.getByRole("tooltip")).toHaveTextContent("Quote");
    await user.keyboard("{Home}{ArrowRight}{Enter}");
    expect(marked(field)).toBe("*|x|*");
    expect(field).toHaveFocus();
    expect(toolbar()).toBeNull();
  });

  it("returns focus and the selection to the field on Escape or Tab", async () => {
    const { field, user } = setup();
    await user.type(field, "keep");
    field.setSelectionRange(1, 3);
    await user.keyboard("{ContextMenu}");
    expect(tool("Bold")).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(toolbar()).toBeNull();
    expect(field).toHaveFocus();
    expect(marked(field)).toBe("k|ee|p");
    await user.keyboard("{ContextMenu}");
    await user.tab();
    expect(toolbar()).toBeNull();
    expect(field).toHaveFocus();
  });

  it("opens and closes from the Formatting button, keeping the selection", async () => {
    const { field, user } = setup();
    const button = screen.getByRole("button", { name: "Formatting" });
    expect(button).toHaveAttribute("aria-expanded", "false");
    await user.type(field, "hi");
    field.setSelectionRange(0, 2);
    await user.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(field).toHaveFocus();
    await user.click(button);
    expect(toolbar()).toBeNull();
    await user.click(button);
    await user.click(tool("Italic"));
    expect(marked(field)).toBe("*|hi|*");
    expect(button).toHaveAttribute("aria-expanded", "false");
  });

  it("shows a tooltip on hover until Escape or leaving", async () => {
    const { field, user } = setup();
    await rightClick(user, field);
    expect(screen.queryByRole("tooltip")).toBeNull();
    await user.hover(tool("Italic"));
    expect(screen.getByRole("tooltip")).toHaveTextContent("ItalicCtrl+I");
    await user.unhover(tool("Italic"));
    expect(screen.queryByRole("tooltip")).toBeNull();
    await user.hover(tool("Strikethrough"));
    expect(screen.getByRole("tooltip")).toHaveTextContent("Strikethrough");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("ends a quick quote with a blank line before the draft", async () => {
    const { ref, field, user } = setup();
    await user.type(field, "Thanks");
    act(() => {
      ref.current?.quote("one\ntwo");
    });
    expect(marked(field)).toBe("> one\n> two\n\n|Thanks");
  });
});

describe("Composer mentions", () => {
  it("points the field at the active suggestion and closes them when focus leaves", async () => {
    const user = userEvent.setup();
    render(
      <Composer
        engine={engineWith()}
        bot={bot}
        participants={[scout, ada]}
        turn={0n}
      />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@");
    const list = screen.getByRole("listbox", { name: "Participants" });
    const [lead, second, everyone] = within(list).getAllByRole("option");
    expect(everyone).toHaveTextContent("Everyone (@all)");
    expect(field).toHaveAttribute("aria-autocomplete", "list");
    expect(field).toHaveAttribute("aria-controls", list.id);
    expect(field).toHaveAttribute("aria-activedescendant", lead?.id);
    await user.keyboard("{ArrowDown}");
    expect(field).toHaveAttribute("aria-activedescendant", second?.id);
    await user.keyboard("{ArrowDown}");
    expect(field).toHaveAttribute("aria-activedescendant", everyone?.id);
    // Past the last, back to the first.
    await user.keyboard("{ArrowDown}");
    expect(field).toHaveAttribute("aria-activedescendant", lead?.id);

    await user.click(document.body);
    expect(screen.queryByRole("listbox", { name: "Participants" })).toBeNull();
    expect(field).not.toHaveAttribute("aria-controls");
    expect(field).not.toHaveAttribute("aria-activedescendant");
    expect(field).toHaveValue("@");
  });

  it("picks from the focused list and returns focus to the field", async () => {
    const user = userEvent.setup();
    render(
      <Composer
        engine={engineWith()}
        bot={bot}
        participants={[scout, ada, ann]}
        turn={0n}
      />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@");
    const list = screen.getByRole("listbox", { name: "Participants" });
    const [lead, , , everyone] = within(list).getAllByRole("option");
    act(() => {
      list.focus();
    });
    expect(list).toHaveFocus();
    await user.keyboard("{End}");
    expect(list).toHaveAttribute("aria-activedescendant", everyone?.id);
    await user.keyboard("{ArrowDown}");
    expect(list).toHaveAttribute("aria-activedescendant", lead?.id);
    await user.keyboard("{Home}{ArrowDown}{Enter}");
    expect(field).toHaveValue("@Ada ");
    expect(field).toHaveFocus();
    expect(screen.queryByRole("listbox", { name: "Participants" })).toBeNull();

    // Escape in the list leaves the draft and goes back to the field.
    await user.clear(field);
    await user.type(field, "@");
    act(() => {
      screen.getByRole("listbox", { name: "Participants" }).focus();
    });
    await user.keyboard("{Escape}");
    expect(field).toHaveFocus();
    expect(field).toHaveValue("@");
    expect(screen.queryByRole("listbox", { name: "Participants" })).toBeNull();
  });

  it("adds a next mention after earlier ones and highlights each", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    render(
      <Composer
        engine={engineWith({ send })}
        bot={bot}
        participants={[scout, ada, ann]}
        turn={0n}
      />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@Ada @");
    const list = screen.getByRole("listbox", { name: "Participants" });
    expect(
      within(list)
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual(["Scout (lead)", "Ann", "Everyone (@all)"]);
    await user.keyboard("n{Enter}");
    expect(field).toHaveValue("@Ada @Ann ");
    expect(
      Array.from(
        document.querySelectorAll(".mention-highlight"),
        (mark) => mark.textContent,
      ),
    ).toEqual(["@Ada", "@Ann"]);
    await user.keyboard("hi{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(bot.sessionId, "@Ada @Ann hi");

    await user.type(field, "@al");
    await user.keyboard("{Enter}");
    expect(field).toHaveValue("@all ");
    expect(document.querySelector(".mention-highlight")).toHaveTextContent(
      "@all",
    );
  });

  it("addresses one of two bots of a name without showing an ID", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    const engine = engineWith({ send });
    const drafts = new Map<bigint, string>();
    const bots = [
      { id: 1, name: "Scout" },
      { id: 5, name: "Scout" },
    ];
    const composer = (
      <Composer
        engine={engine}
        bot={bot}
        participants={participantsOf(1, [1, 5], bots)}
        drafts={drafts}
        turn={0n}
      />
    );
    const { unmount } = render(composer);
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@sc");
    expect(
      screen.getAllByRole("option").map((option) => option.textContent),
    ).toEqual(["Scout (1) (lead)", "Scout (2)"]);
    await user.keyboard("{ArrowDown}{Enter}");
    expect(field).toHaveValue("@Scout (2) ");
    expect(document.querySelector(".mention-highlight")).toHaveTextContent(
      "@Scout (2)",
    );
    await user.keyboard("ship it");

    // Left and opened again, it still names the same bot.
    unmount();
    render(composer);
    const again = screen.getByRole("textbox", { name: "Message" });
    expect(again).toHaveValue("@Scout (2) ship it");
    await user.type(again, "{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(bot.sessionId, "@#5 ship it");
    expect(again).toHaveValue("");
  });

  it("limits the message as sent, not as shown", () => {
    const send = vi.fn(() => true);
    render(
      <Composer
        engine={engineWith({ send })}
        bot={bot}
        participants={[
          { ...scout, label: "Scout (1)" },
          { id: 5, name: "Scout", label: "Scout (2)" },
        ]}
        turn={0n}
      />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    // "@#5 " and the rest are 16384 bytes; what the field shows is longer.
    const rest = "x".repeat(16_380);
    fireEvent.change(field, { target: { value: `@Scout (2) ${rest}` } });
    expect(field).toHaveAttribute("aria-invalid", "false");
    fireEvent.keyDown(field, { key: "Enter" });
    expect(send).toHaveBeenCalledExactlyOnceWith(bot.sessionId, `@#5 ${rest}`);

    fireEvent.change(field, { target: { value: `@Scout (2) ${rest}x` } });
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(
      screen.getByText("Too long: 16385 of 16384 bytes."),
    ).toBeInTheDocument();
  });
});

describe("Composer to several participants", () => {
  const participants = [scout, ada];
  const override: ModelOverride = { provider: "codex", model: "gpt-5" };

  function several(engine: Engine, replies = 0) {
    render(
      <Composer
        engine={engine}
        bot={bot}
        participants={participants}
        turn={replies > 0 ? 7n : 0n}
        replies={replies}
        model={<Button>Account and model for this chat: x</Button>}
        override={override}
      />,
    );
    return screen.getByRole("textbox", { name: "Message" });
  }

  it("lets each bot keep its own model and never sends a shared one", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    const field = several(engineWith({ send }));

    await user.type(field, "@Ada ");
    expect(
      screen.getByRole("button", { name: /^Account and model for this chat/u }),
    ).toBeInTheDocument();
    await user.clear(field);
    await user.type(field, "@all hi");
    expect(
      screen.queryByRole("button", {
        name: /^Account and model for this chat/u,
      }),
    ).toBeNull();
    await user.keyboard("{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(bot.sessionId, "@all hi");

    // One addressee keeps the chat's choice.
    await user.type(field, "@Ada hi{Enter}");
    expect(send).toHaveBeenLastCalledWith(bot.sessionId, "@Ada hi", override);
  });

  it("sends a message that names no one to the lead, on the chat's choice", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    const field = several(engineWith({ send }));

    await user.type(field, "who can check this?");
    expect(field).toHaveAccessibleDescription(
      /The lead answers and can bring in others\./u,
    );
    expect(
      screen.getByRole("button", { name: /^Account and model for this chat/u }),
    ).toBeInTheDocument();
    await user.keyboard("{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "who can check this?",
      override,
    );
  });

  it("holds back a command that would run once per bot", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    const field = several(engineWith({ send }));

    await user.type(field, "@all /run printf x{Enter}");
    expect(send).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
    expect(
      screen.getByText("A command goes to one participant. Mention only one."),
    ).not.toHaveClass("sr-only");

    await user.clear(field);
    await user.type(field, "@Ada /run printf x{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "@Ada /run printf x",
      override,
    );
  });

  it("stops every open reply at once", async () => {
    const user = userEvent.setup();
    const cancel = vi.fn(() => Promise.resolve(true));
    several(engineWith({ cancel }), 2);
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Stop all replies" }));
    expect(cancel).toHaveBeenCalledExactlyOnceWith(bot.sessionId, 7n);
  });
});

describe("Composer sending", () => {
  it("sends on Enter, adds a line on Shift+Enter, and labels the key Send", async () => {
    const { engine, field, user } = setup();
    expect(field).toHaveAttribute("enterkeyhint", "send");
    await user.type(field, "one{Shift>}{Enter}{/Shift}two{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "one\ntwo");
    expect(field).toHaveValue("");
  });

  it("leaves a composing Enter to the input method and sends on the real one after it", () => {
    const { engine, field } = setup();
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    // Chrome: the Enter that ends the composition is composing…
    expect(fireEvent.keyDown(field, { key: "Enter", isComposing: true })).toBe(
      true,
    );
    fireEvent.compositionEnd(field);
    expect(engine.send).not.toHaveBeenCalled();
    // …and for Korean a real Enter follows at once.
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "안녕");
  });

  it("only confirms on Safari's Enter just after a composition ends", () => {
    vi.spyOn(Date, "now").mockReturnValue(1_000);
    const { engine, field } = setup();
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    // Safari ends the composition before the keydown, which then does not
    // look composing.
    fireEvent.compositionEnd(field);
    expect(fireEvent.keyDown(field, { key: "Enter" })).toBe(false);
    fireEvent.keyUp(field, { key: "Enter" });
    expect(engine.send).not.toHaveBeenCalled();
    expect(field).toHaveValue("안녕");
    fireEvent.keyDown(field, { key: "Enter" });
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "안녕");
  });

  it("sends on a later Enter after a tap ended the composition", () => {
    let now = 1_000;
    vi.spyOn(Date, "now").mockImplementation(() => now);
    const { engine, field } = setup();
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    // A tap elsewhere in the field ends the composition, with no key.
    fireEvent.pointerDown(field, { pointerType: "touch" });
    fireEvent.compositionEnd(field);
    now += 400;
    expect(fireEvent.keyDown(field, { key: "Enter" })).toBe(false);
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "안녕");
  });

  it("sends on Enter once another key follows the end of a composition", () => {
    const { engine, field } = setup();
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕 " } });
    fireEvent.compositionEnd(field);
    fireEvent.keyDown(field, { key: " " });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "안녕 ");
  });

  it("keeps focus in the field on Send and Stop, and never takes it there", async () => {
    const { engine, field, user } = setup(7n);
    await user.type(field, "first");
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "first");
    expect(field).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "Stop the reply" }));
    expect(engine.cancel).toHaveBeenCalledExactlyOnceWith(10n, 7n);
    expect(field).toHaveFocus();
    await user.type(field, "second");
    await user.click(document.body);
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenLastCalledWith(10n, "second");
    expect(field).not.toHaveFocus();
  });

  it("sends a draft still composing from Send and keeps the field ready", async () => {
    const { engine, field, user } = setup();
    await user.click(field);
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "안녕");
    expect(field).toHaveValue("");
    expect(field).toHaveFocus();
    await user.keyboard("next{Enter}");
    expect(engine.send).toHaveBeenLastCalledWith(10n, "next");
  });

  it("grows by rows, and shrinks back, where field-sizing is missing", async () => {
    // jsdom knows field-sizing but has no layout: a 20px line inside 8px of
    // padding at each edge.
    vi.spyOn(CSS, "supports").mockReturnValue(false);
    const style = document.createElement("style");
    style.textContent =
      "textarea { line-height: 20px; padding-top: 8px; padding-bottom: 8px; }";
    document.head.append(style);
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(
      function (this: Element) {
        if (!(this instanceof HTMLTextAreaElement)) {
          return 0;
        }
        return 16 + 20 * Math.max(this.rows, this.value.split("\n").length);
      },
    );
    try {
      const { field, user } = setup();
      expect(field.rows).toBe(1);
      await user.type(
        field,
        "one{Shift>}{Enter}{/Shift}two{Shift>}{Enter}{/Shift}three",
      );
      expect(field.rows).toBe(3);
      await user.keyboard("{Enter}");
      expect(field).toHaveValue("");
      expect(field.rows).toBe(1);
    } finally {
      style.remove();
    }
  });
});
