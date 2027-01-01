import { createRef } from "react";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Bot, Engine, ModelOverride } from "../connection";
import { RequestError } from "../connection/http";
import { haptic } from "../../ios";
import { pressTwice } from "../../test/press";
import { Button, ContextMenu, Input } from "../../ui";
import { Composer, type ComposerHandle } from "./Composer";
import { participantsOf, type Participant } from "./mention";

vi.mock(import("../../ios"), async (importOriginal) => ({
  ...(await importOriginal()),
  haptic: vi.fn(),
}));

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };
const scout: Participant = { id: 1, name: "Scout", label: "Scout" };
const ada: Participant = { id: 2, name: "Ada", label: "Ada" };
const ann: Participant = { id: 3, name: "Ann", label: "Ann" };

function macUserAgent() {
  vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0)",
  );
}

function engineWith(overrides: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots: [bot],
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
    ...overrides,
  };
}

function setup(turn = 0n) {
  const engine = engineWith();
  const ref = createRef<ComposerHandle>();
  render(
    <>
      <Composer ref={ref} engine={engine} bot={bot} turn={turn} />
      <ContextMenu />
    </>,
  );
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

/** Opens the formatting tools from the field's menu. */
async function rightClick(
  user: ReturnType<typeof userEvent.setup>,
  field: HTMLTextAreaElement,
) {
  await user.pointer({ keys: "[MouseRight]", target: field });
  await user.click(screen.getByRole("menuitem", { name: "Format" }));
}

/** The field's value with its selection marked by `|`. */
function marked(field: HTMLTextAreaElement): string {
  const { value, selectionStart: start, selectionEnd: end } = field;
  return start === end
    ? `${value.slice(0, start)}|${value.slice(start)}`
    : `${value.slice(0, start)}|${value.slice(start, end)}|${value.slice(end)}`;
}

/** A phone, whose model choice sits under the field instead of the header. */
function narrow() {
  vi.stubGlobal("matchMedia", (media: string) => ({
    matches: false,
    media,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("Composer lists", () => {
  const LINE = "{Shift>}{Enter}{/Shift}";

  it("goes on with a list, ends it at an empty item, and sends it as written", async () => {
    const { engine, field, user } = setup();
    await user.type(field, `- one${LINE}two${LINE}`);
    expect(marked(field)).toBe("- one\n- two\n- |");
    await user.keyboard(`${LINE}**end**`);
    expect(marked(field)).toBe("- one\n- two\n\n**end**|");
    await user.keyboard("{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      10n,
      "- one\n- two\n\n**end**",
    );
  });

  it("moves an item with Tab, which elsewhere still steps through the bots", async () => {
    const onStep = vi.fn();
    render(
      <Composer engine={engineWith()} bot={bot} turn={0n} onStep={onStep} />,
    );
    const user = userEvent.setup();
    const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
      name: "Message",
    });
    await user.type(field, `- one${LINE}two{Tab}`);
    expect(marked(field)).toBe("- one\n  - two|");
    await user.keyboard("{Shift>}{Tab}{/Shift}");
    expect(marked(field)).toBe("- one\n- two|");
    expect(onStep).not.toHaveBeenCalled();
    await user.keyboard("{Shift>}{Tab}{/Shift}");
    expect(onStep).toHaveBeenCalledExactlyOnceWith(-1);
    await user.keyboard("{Escape}{Tab}");
    expect(field).toHaveValue("- one\n- two");
    expect(field).not.toHaveFocus();
  });

  it("leaves a draft of a node command as written", async () => {
    const { field, user } = setup();
    const drawn = () => document.querySelector("[data-drawn]");
    await user.type(field, "echo **a**");
    expect(drawn()).toHaveTextContent("echo **a**");
    await user.clear(field);
    await user.type(field, "/run echo **a**");
    expect(drawn()).toBeNull();
  });
});

describe("Composer composition", () => {
  it("keeps text an input method commits before the input event, as in Firefox", async () => {
    const { engine, field, user } = setup();
    await user.type(field, "- ");
    fireEvent.compositionStart(field);
    field.setRangeText("한글", 2, 2, "end");
    fireEvent.compositionEnd(field, { data: "한글" });
    expect(field).toHaveValue("- 한글");
    fireEvent.input(field);
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "- 한글");
  });
});

describe("Composer formatting", () => {
  it("opens every tool from the menu, even in an empty draft beside Stop", async () => {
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
    expect(tool("Strikethrough")).toHaveAccessibleDescription("Ctrl+Shift+X");
    expect(tool("Inline code")).toHaveAccessibleDescription("Ctrl+Shift+E");
    expect(tool("Quote")).toHaveAccessibleDescription("Ctrl+Shift+9");
    expect(tool("Quote")).toHaveAttribute(
      "aria-keyshortcuts",
      "Control+Shift+9",
    );
    expect(field).toHaveFocus();
    expect(
      screen.getByRole("button", { name: "Stop the reply" }),
    ).toBeInTheDocument();
  });

  it("keeps the browser's menu on Shift+right-click and touch long-press", () => {
    const { field } = setup();
    expect(fireEvent.contextMenu(field, { button: 2, shiftKey: true })).toBe(
      true,
    );
    fireEvent.pointerDown(field, { pointerType: "touch" });
    expect(fireEvent.contextMenu(field)).toBe(true);
    expect(screen.queryByRole("menu")).toBeNull();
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

  it.each([
    { key: "X", code: "KeyX", once: "say ~~|hello|~~ now" },
    { key: "E", code: "KeyE", once: "say `|hello|` now" },
    // Shift+9 types "(" on a US layout and ")" on a Korean or German one.
    { key: "(", code: "Digit9", once: "> say |hello| now" },
    { key: ")", code: "Digit9", once: "> say |hello| now" },
  ])(
    "toggles a format with Ctrl+Shift and $code typing $key, keeping the selection",
    ({ key, code, once }) => {
      const { field } = setup();
      fireEvent.change(field, { target: { value: "say hello now" } });
      field.focus();
      field.setSelectionRange(4, 9);
      const press = { key, code, ctrlKey: true, shiftKey: true };
      // Handled, so the browser does not act on it too.
      expect(fireEvent.keyDown(field, press)).toBe(false);
      expect(marked(field)).toBe(once);
      // Held down, it neither toggles back nor reaches the browser.
      expect(fireEvent.keyDown(field, { ...press, repeat: true })).toBe(false);
      expect(marked(field)).toBe(once);
      fireEvent.keyDown(field, press);
      expect(marked(field)).toBe("say |hello| now");
      expect(field).toHaveFocus();
    },
  );

  it("leaves cut, plain Ctrl+E and Ctrl+9, and Ctrl+Shift+B to the browser", () => {
    const { field } = setup();
    fireEvent.change(field, { target: { value: "keep" } });
    field.setSelectionRange(0, 4);
    for (const press of [
      { key: "x", code: "KeyX", ctrlKey: true },
      { key: "e", code: "KeyE", ctrlKey: true },
      { key: "9", code: "Digit9", ctrlKey: true },
      { key: "B", code: "KeyB", ctrlKey: true, shiftKey: true },
      { key: "X", code: "KeyX", ctrlKey: true, shiftKey: true, altKey: true },
    ]) {
      expect(fireEvent.keyDown(field, press)).toBe(true);
    }
    expect(marked(field)).toBe("|keep|");
  });

  it("uses Command on Apple systems and leaves Ctrl+B to the caret", () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0)",
    );
    const { field } = setup();
    fireEvent.contextMenu(field);
    fireEvent.click(screen.getByRole("menuitem", { name: "Format" }));
    expect(tool("Bold")).toHaveAccessibleDescription("⌘B");
    expect(tool("Bold")).toHaveAttribute("aria-keyshortcuts", "Meta+B");
    expect(tool("Quote")).toHaveAccessibleDescription("⇧⌘9");
    expect(tool("Quote")).toHaveAttribute("aria-keyshortcuts", "Meta+Shift+9");
    fireEvent.keyDown(field, { key: "Escape" });
    fireEvent.keyDown(field, { key: "b", code: "KeyB", ctrlKey: true });
    expect(field).toHaveValue("");
    fireEvent.keyDown(field, { key: "b", code: "KeyB", metaKey: true });
    expect(field).toHaveValue("****");
    // Command keeps the letter small on macOS, even with Shift.
    fireEvent.change(field, { target: { value: "" } });
    fireEvent.keyDown(field, {
      key: "x",
      code: "KeyX",
      metaKey: true,
      shiftKey: true,
    });
    expect(field).toHaveValue("~~~~");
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
    fireEvent.change(field, { target: { value: "" } });
    fireEvent.keyDown(field, {
      key: "ㄸ",
      code: "KeyE",
      ctrlKey: true,
      shiftKey: true,
    });
    expect(field).toHaveValue("``");
  });

  it("sends the Markdown as typed", async () => {
    const { engine, field, user } = setup();
    await user.click(field);
    await user.keyboard("{Control>}b{/Control}hi{Control>}b{/Control}{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "**hi**");
    expect(field).toHaveValue("");
  });

  it("opens from the menu on Shift+F10 with focus on the tools and arrow keys between them", async () => {
    const { field, user } = setup();
    await user.type(field, "x");
    field.setSelectionRange(0, 1);
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(screen.getByRole("menuitem", { name: "Cut" })).toHaveFocus();
    await user.keyboard("{End}{Enter}");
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
    await user.keyboard("{ContextMenu}{End}{Enter}");
    expect(tool("Bold")).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(toolbar()).toBeNull();
    expect(field).toHaveFocus();
    expect(marked(field)).toBe("k|ee|p");
    await user.keyboard("{ContextMenu}{End}{Enter}");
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

  it("completes and highlights at a Korean caret before existing text without submitting", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    render(
      <Composer
        engine={engine}
        bot={bot}
        participants={[scout, ada]}
        turn={0n}
      />,
    );
    const field = screen.getByRole<HTMLTextAreaElement>("textbox");
    fireEvent.change(field, { target: { value: "한글@기존 문장" } });
    field.setSelectionRange(3, 3);
    fireEvent.select(field);
    await user.click(screen.getByRole("option", { name: "Ada" }));
    expect(marked(field)).toBe("한글@Ada |기존 문장");
    expect(engine.send).not.toHaveBeenCalled();
    expect(document.querySelector(".mention-highlight")).toHaveTextContent(
      "@Ada",
    );
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "한글@Ada 기존 문장",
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

describe("Composer with bots that are not of the chat", () => {
  const bots = [
    { id: 1, name: "Scout" },
    { id: 2, name: "Ada" },
    { id: 3, name: "Ann" },
  ];
  const saved: ModelOverride = {
    provider: "codex",
    accountId: 4,
    model: "fast-model",
    effort: "low",
    fast: false,
  };

  function direct(known: readonly { id: number; name: string }[] = bots) {
    const engine = engineWith();
    const onRecipient = vi.fn();
    render(
      <Composer
        engine={engine}
        bot={bot}
        participants={participantsOf(1, [], known)}
        turn={0n}
        model={<Button>Fast model</Button>}
        override={saved}
        onRecipient={onRecipient}
      />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    return { engine, field, onRecipient, user: userEvent.setup() };
  }

  const options = () =>
    screen.queryAllByRole("option").map((option) => option.textContent);
  const marks = () =>
    Array.from(
      document.querySelectorAll(".mention-highlight"),
      (mark) => mark.textContent,
    );

  it("lists other bots as references and keeps the own bot and selected model", async () => {
    const { engine, field, onRecipient, user } = direct();
    expect(
      screen.queryByRole("button", { name: "Mention a participant" }),
    ).toBeNull();

    await user.type(field, "@");
    const list = screen.getByRole("listbox", { name: "Bots" });
    const others = within(list).getByRole("group", {
      name: "Other bots · reference only",
    });
    expect(
      within(others)
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual(["Ada", "Ann"]);
    expect(options()).toEqual(["Scout", "Ada", "Ann"]);
    await user.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    expect(field).toHaveValue("@Ann ");
    expect(marks()).toEqual(["@Ann"]);
    expect(onRecipient).toHaveBeenLastCalledWith(1);
    await user.keyboard("look at this{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "@Ann look at this",
      saved,
    );
    expect(onRecipient).toHaveBeenLastCalledWith(1);
  });

  it("keeps the model on a phone while several bots are referenced", async () => {
    narrow();
    const { engine, field, onRecipient, user } = direct();
    expect(screen.getByRole("button", { name: "Fast model" })).toBeVisible();
    await user.type(field, "@Ada @");
    expect(options()).toEqual(["Scout", "Ada", "Ann"]);
    await user.keyboard("{Enter}compare");
    expect(field).toHaveValue("@Ada @Scout compare");
    expect(screen.getByRole("button", { name: "Fast model" })).toBeVisible();
    expect(onRecipient).toHaveBeenLastCalledWith(1);
    await user.keyboard("{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "@Ada @Scout compare",
      saved,
    );
  });

  it("sends an @ that names no one as plain text, without a word about it", async () => {
    const { engine, field, user } = direct();
    for (const text of ["@Nobody hi", "@all hi", "@"]) {
      await user.type(field, text);
      if (text === "@") {
        await user.keyboard("{Escape}");
      }
      expect(screen.queryByRole("listbox")).toBeNull();
      expect(screen.queryByText("No matching participants")).toBeNull();
      expect(marks()).toEqual([]);
      expect(field).toHaveAccessibleDescription(
        "Enter to send, Shift+Enter for a new line.",
      );
      await user.keyboard("{Enter}");
      expect(engine.send).toHaveBeenLastCalledWith(bot.sessionId, text, saved);
      expect(field).toHaveValue("");
    }
  });

  it("sends the ID of a guest that shares its name", async () => {
    const { engine, field, user } = direct([
      ...bots,
      { id: 5, name: "Scout" },
      { id: 6, name: "Ada" },
    ]);
    await user.type(field, "@sc");
    expect(options()).toEqual(["Scout (1)", "Scout (2)"]);
    await user.keyboard("{ArrowDown}{Enter}hi{Enter}");
    expect(engine.send).toHaveBeenLastCalledWith(
      bot.sessionId,
      "@#5 hi",
      saved,
    );
    await user.type(field, "@ad{ArrowDown}{Enter}hi{Enter}");
    expect(engine.send).toHaveBeenLastCalledWith(
      bot.sessionId,
      "@#6 hi",
      saved,
    );
  });

  it("references inline and repeated bots without losing suffix text, drafts or model choice", async () => {
    const { engine, field, onRecipient, user } = direct([
      ...bots,
      { id: 5, name: "Ada" },
    ]);
    const input = field as HTMLTextAreaElement;
    fireEvent.change(input, { target: { value: "앞@뒤 내용" } });
    input.setSelectionRange(2, 2);
    fireEvent.select(input);
    await user.click(screen.getByRole("option", { name: "Ada (2)" }));
    expect(marked(input)).toBe("앞@Ada (2) |뒤 내용");
    expect(marks()).toEqual(["@Ada (2)"]);
    expect(onRecipient).toHaveBeenLastCalledWith(1);
    await user.keyboard("@ad{ArrowDown}{Enter}");
    expect(marked(input)).toBe("앞@Ada (2) @Ada (2) |뒤 내용");
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "앞@#5 @#5 뒤 내용",
      saved,
    );
  });

  it("restores inline direct aliases from the wire draft and keeps the selected model", async () => {
    const engine = engineWith();
    const drafts = new Map([[bot.sessionId, "앞 @#5! 뒤"]]);
    render(
      <Composer
        engine={engine}
        bot={bot}
        participants={participantsOf(1, [], [...bots, { id: 5, name: "Ada" }])}
        drafts={drafts}
        override={saved}
        turn={0n}
      />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    expect(field).toHaveValue("앞 @Ada (2)! 뒤");
    expect(marks()).toEqual(["@Ada (2)"]);
    expect(drafts.get(bot.sessionId)).toBe("앞 @#5! 뒤");
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "앞 @#5! 뒤",
      saved,
    );
  });

  it("leaves @other command-looking references as prose and command arguments literal", async () => {
    const { engine, field, user } = direct();
    await user.type(field, "@Ann /run echo @Ada");
    expect(screen.queryByRole("listbox", { name: "Commands" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenLastCalledWith(
      bot.sessionId,
      "@Ann /run echo @Ada",
      saved,
    );
    await user.type(field, "@Scout /run echo @Ada");
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenLastCalledWith(
      bot.sessionId,
      "@Scout /run echo @Ada",
      saved,
    );
  });

  it("lists a group's guests after everyone, which no quick pick reaches first", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    render(
      <Composer
        engine={engine}
        bot={bot}
        participants={participantsOf(
          1,
          [1, 2],
          [...bots, { id: 7, name: "Alma" }],
        )}
        turn={0n}
      />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "@");
    expect(options()).toEqual([
      "Scout (lead)",
      "Ada",
      "Everyone (@all)",
      "Ann",
      "Alma",
    ]);
    await user.keyboard("al");
    expect(options()).toEqual(["Everyone (@all)", "Alma"]);
    await user.keyboard("{Enter}hi{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "@Alma hi",
    );

    // An unknown one is still held back in a group.
    await user.type(field, "@Alma @Nobody hi{Enter}");
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
    expect(engine.send).toHaveBeenCalledTimes(1);
  });
});

describe("Composer to several participants", () => {
  const participants = [scout, ada];

  function several(engine: Engine, replies = 0) {
    render(
      <Composer
        engine={engine}
        bot={bot}
        participants={participants}
        turn={replies > 0 ? 7n : 0n}
        replies={replies}
        model={<Button>Sign in to AI in Settings</Button>}
      />,
    );
    return screen.getByRole("textbox", { name: "Message" });
  }

  it("shows the way to set a model up only to the one bot asked on a phone", async () => {
    narrow();
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    const field = several(engineWith({ send }));
    const setup = () =>
      screen.queryByRole("button", { name: "Sign in to AI in Settings" });

    await user.type(field, "@Ada ");
    expect(setup()).toBeInTheDocument();
    await user.clear(field);
    await user.type(field, "@all hi");
    expect(setup()).not.toBeInTheDocument();
    await user.keyboard("{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(bot.sessionId, "@all hi");
  });

  it("sends a message that names no one to the lead", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    const field = several(engineWith({ send }));

    await user.type(field, "who can check this?");
    await user.keyboard("{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "who can check this?",
    );
  });

  it("completes a node command for the participant picked with @", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    const field = several(engine);

    await user.type(field, "@Ad{Enter}/");
    const list = screen.getByRole("listbox", { name: "Commands" });
    const options = within(list).getAllByRole("option");
    expect(options).toHaveLength(4);
    expect(options[0]).toHaveAccessibleName(/\/run/u);
    expect(options[1]).toHaveAccessibleName(/\/read/u);
    expect(options[2]).toHaveAccessibleName(/\/write/u);
    expect(options[3]).toHaveAccessibleName(/\/computer/u);
    await user.click(within(list).getByRole("option", { name: /\/read/u }));
    expect(field).toHaveFocus();
    expect(field).toHaveValue("@Ada /read ");
    expect(engine.send).not.toHaveBeenCalled();
    await user.keyboard("notes.txt{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "@Ada /read notes.txt",
    );
  });

  it("offers no commands for multiple or unknown participants", async () => {
    const user = userEvent.setup();
    const field = several(engineWith());
    for (const draft of ["@all /", "@Ada @Scout /r", "@Unknown /"]) {
      await user.clear(field);
      await user.type(field, draft);
      expect(screen.queryByRole("listbox", { name: "Commands" })).toBeNull();
    }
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
    );
  });

  it("stops every open reply at once", async () => {
    const user = userEvent.setup();
    const cancel = vi.fn(() => Promise.resolve(true));
    several(engineWith({ cancel }), 2);
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
    await pressTwice(
      user,
      screen.getByRole("button", { name: "Stop all replies" }),
    );
    expect(cancel).toHaveBeenCalledExactlyOnceWith(bot.sessionId, 7n);
  });

  it("keeps Send, disabled, for a draft that cannot be sent while replies are open", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    const field = several(engine, 2);

    await user.type(field, "@all /run printf x{Enter}");
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
    expect(
      screen.queryByRole("button", { name: "Stop all replies" }),
    ).toBeNull();
    expect(engine.send).not.toHaveBeenCalled();
    expect(engine.cancel).not.toHaveBeenCalled();
  });
});

describe("Composer images", () => {
  /** This page's own copies of `count` images, sent along to show at once. */
  const previews = (count: number): unknown =>
    Array<unknown>(count).fill(
      expect.objectContaining({
        image: expect.any(Blob) as unknown,
        url: expect.stringMatching(/^data:image\/png;/u) as unknown,
      }),
    );

  /** What a message goes out with, for images uploaded as `imageIds`. */
  const sentWith = (imageIds: readonly string[]) => ({
    imageIds,
    images: previews(imageIds.length),
    fileIds: [],
    files: [],
  });

  const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

  /** A file that is a PNG by its content; `last` tells it from others. */
  function png(last: number, size = 9): File {
    const bytes = new Uint8Array(size);
    bytes.set(PNG);
    bytes[size - 1] = last;
    return new File([bytes], `${last.toString()}.png`, { type: "image/png" });
  }

  /** The ID `upload` answers for `png(last)`. */
  const idOf = (last: number) => last.toString(16).padStart(32, "0");
  const upload = async (image: Blob) =>
    idOf(new Uint8Array(await image.arrayBuffer()).at(-1) ?? 0);

  function show(overrides: Partial<Engine> = {}, turn = 0n) {
    const drafts = new Map<bigint, string>();
    const engine = engineWith({ uploadImage: upload, ...overrides });
    const composer = (sessionId: bigint) => (
      <Composer
        key={sessionId.toString()}
        engine={engine}
        bot={{ ...bot, sessionId }}
        drafts={drafts}
        turn={turn}
      />
    );
    const view = render(composer(10n));
    return {
      engine,
      drafts,
      open: (sessionId: bigint) => {
        view.rerender(composer(sessionId));
      },
      user: userEvent.setup({ applyAccept: false }),
    };
  }

  function chooser(): HTMLInputElement {
    const input = document.querySelector<HTMLInputElement>("input[type=file]");
    if (input === null) {
      throw new Error("no file chooser");
    }
    return input;
  }

  /** What the app shows for `png(last)`. */
  const sourceOf = (last: number) =>
    `data:image/png;base64,${btoa(String.fromCharCode(...PNG, last))}`;
  const field = () => screen.getByRole("textbox", { name: "Message" });
  const sendButton = () => screen.getByRole("button", { name: "Send message" });
  const preview = (position: number) =>
    screen.getByRole("button", { name: `Preview image ${String(position)}` });
  const removers = () =>
    screen
      .queryAllByRole("button", { name: /^Remove image \d$/u })
      .map((button) => button.getAttribute("aria-label"));

  it("sends the chosen images alone, in order, without a removed one", async () => {
    const { engine, drafts, user } = show();
    await user.upload(chooser(), [png(1), png(2), png(3)]);
    await waitFor(() => {
      expect(sendButton()).toBeEnabled();
    });
    expect(removers()).toEqual([
      "Remove image 1",
      "Remove image 2",
      "Remove image 3",
    ]);
    // It counts as an unsent message, which nothing may write over.
    expect(drafts.get(10n)).toBe("");

    await user.click(screen.getByRole("button", { name: "Remove image 2" }));
    expect(removers()).toEqual(["Remove image 1", "Remove image 2"]);
    await user.click(sendButton());
    await waitFor(() => {
      expect(removers()).toEqual([]);
    });
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      10n,
      "",
      undefined,
      sentWith([idOf(1), idOf(3)]),
    );
    expect(drafts.has(10n)).toBe(false);
    expect(sendButton()).toBeDisabled();
  });

  it("keeps the draft when an upload fails and uploads only the rest again", async () => {
    const uploadImage = vi
      .fn(upload)
      .mockImplementationOnce(upload)
      .mockRejectedValueOnce(new RequestError(429, "limited"));
    const { engine, user } = show({ uploadImage });
    await user.upload(chooser(), [png(1), png(2)]);
    await user.type(field(), "look");
    await waitFor(() => {
      expect(sendButton()).toBeEnabled();
    });
    await user.keyboard("{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Not sent. Too many requests.",
    );
    expect(engine.send).not.toHaveBeenCalled();
    expect(field()).toHaveValue("look");
    expect(removers()).toHaveLength(2);

    await user.click(sendButton());
    await waitFor(() => {
      expect(field()).toHaveValue("");
    });
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      10n,
      "look",
      undefined,
      sentWith([idOf(1), idOf(2)]),
    );
    expect(uploadImage).toHaveBeenCalledTimes(3);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps the draft when the connection is gone once uploaded", async () => {
    const { user } = show({ send: vi.fn(() => false) });
    await user.upload(chooser(), png(1));
    await waitFor(() => {
      expect(sendButton()).toBeEnabled();
    });
    await user.click(sendButton());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Not sent. Check the connection and try again.",
    );
    expect(removers()).toHaveLength(1);
  });

  it("goes on sending once in another chat, whose draft stays its own", async () => {
    let finish: (id: string) => void = () => undefined;
    const uploadImage = vi.fn(
      () =>
        new Promise<string>((resolve) => {
          finish = resolve;
        }),
    );
    const { engine, drafts, open, user } = show({ uploadImage });
    await user.upload(chooser(), png(1));
    await user.type(field(), "mine");
    await waitFor(() => {
      expect(sendButton()).toBeEnabled();
    });
    await user.keyboard("{Enter}{Enter}");
    expect(field()).toHaveAttribute("readonly");
    expect(sendButton()).toBeDisabled();

    open(11n);
    expect(removers()).toEqual([]);
    expect(field()).toHaveValue("");
    await user.type(field(), "other");
    // Back while it is still on its way, the draft is as it was, and fixed.
    open(10n);
    expect(field()).toHaveValue("mine");
    expect(field()).toHaveAttribute("readonly");
    expect(removers()).toHaveLength(1);

    await act(async () => {
      finish(idOf(1));
      await Promise.resolve();
    });
    await waitFor(() => {
      expect(field()).toHaveValue("");
    });
    expect(uploadImage).toHaveBeenCalledOnce();
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      10n,
      "mine",
      undefined,
      sentWith([idOf(1)]),
    );
    expect([...drafts]).toEqual([[11n, "other"]]);
  });

  it("judges a file by its content and size and keeps the ones that fit", async () => {
    const { user } = show();
    await user.upload(
      chooser(),
      new File(["not a picture"], "cat.png", { type: "image/png" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Only images can be attached to this engine.",
    );
    expect(removers()).toEqual([]);

    await user.upload(
      chooser(),
      [1, 2, 3, 4, 5, 6, 7].map((n) => png(n)),
    );
    await waitFor(() => {
      expect(screen.getByRole("alert")).toHaveTextContent(
        "A message can hold up to 6 images and files, the images 8 MiB in total.",
      );
    });
    expect(removers()).toHaveLength(6);
    // An edit answers the problem.
    await user.type(field(), "x");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("takes pasted pictures, but the text of a copied document", async () => {
    show();
    const files = [png(1)];
    // `fireEvent` returns false when the browser's own paste is prevented.
    expect(
      fireEvent.paste(field(), {
        clipboardData: { files, types: ["text/plain", "text/html", "Files"] },
      }),
    ).toBe(true);
    expect(
      fireEvent.paste(field(), {
        clipboardData: { files, types: ["text/html", "Files"] },
      }),
    ).toBe(false);
    await waitFor(() => {
      expect(removers()).toHaveLength(1);
    });
  });
  it("previews a pasted image without uploading or changing the draft", async () => {
    const uploadImage = vi.fn(upload);
    const { engine, drafts, user } = show({ uploadImage });
    const files = [png(1), png(2)];
    await user.type(field(), "keep this draft");
    expect(
      fireEvent.paste(field(), {
        clipboardData: { files, types: ["Files"] },
      }),
    ).toBe(false);
    await waitFor(() => {
      expect(removers()).toHaveLength(2);
    });
    expect(drafts.get(10n)).toBe("keep this draft");

    const trigger = preview(2);
    await user.click(trigger);
    const dialog = await screen.findByRole("dialog", { name: "Image 2 of 2" });
    expect(
      within(dialog).getByRole("img", { name: "Image 2 of 2" }),
    ).toHaveAttribute("src", sourceOf(2));
    expect(uploadImage).not.toHaveBeenCalled();
    expect(engine.send).not.toHaveBeenCalled();
    expect(drafts.get(10n)).toBe("keep this draft");

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => {
      expect(trigger).toHaveFocus();
    });

    await user.click(trigger);
    await user.click(screen.getByRole("img", { name: "Image 2 of 2" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => {
      expect(trigger).toHaveFocus();
    });
    expect(field()).toHaveValue("keep this draft");

    await user.click(screen.getByRole("button", { name: "Remove image 1" }));
    expect(removers()).toEqual(["Remove image 1"]);
    expect(field()).toHaveValue("keep this draft");
    expect(drafts.get(10n)).toBe("keep this draft");
    expect(uploadImage).not.toHaveBeenCalled();
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("goes through the images of a draft by arrow, which stays as it was", async () => {
    const uploadImage = vi.fn(upload);
    const { engine, drafts, user } = show({ uploadImage });
    await user.upload(chooser(), [png(1), png(2), png(3)]);
    await user.type(field(), "keep this draft");
    await waitFor(() => {
      expect(sendButton()).toBeEnabled();
    });
    const expectShown = (position: number) => {
      const name = `Image ${String(position)} of 3`;
      expect(
        within(screen.getByRole("dialog", { name })).getByRole("img", { name }),
      ).toHaveAttribute("src", sourceOf(position));
    };

    await user.click(preview(2));
    expectShown(2);
    // On the viewer itself, not on one of its buttons.
    expect(screen.getByRole("dialog")).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expectShown(3);
    await user.keyboard("{ArrowRight}");
    expectShown(1);
    await user.keyboard("{ArrowLeft}");
    expectShown(3);
    await user.keyboard("{ArrowLeft}");
    expectShown(2);
    // With a modifier the key is the browser's, such as to go back.
    await user.keyboard("{Alt>}{ArrowLeft}{/Alt}");
    expectShown(2);
    await user.click(screen.getByRole("button", { name: "Previous image" }));
    expectShown(1);
    await user.click(screen.getByRole("button", { name: "Next image" }));
    await user.click(screen.getByRole("button", { name: "Next image" }));
    expectShown(3);
    // The keys work from the close button too.
    await user.tab();
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expectShown(1);
    await user.keyboard("{ArrowLeft}");
    expectShown(3);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => {
      expect(preview(3)).toHaveFocus();
    });
    expect(field()).toHaveValue("keep this draft");
    expect(drafts.get(10n)).toBe("keep this draft");
    expect(uploadImage).not.toHaveBeenCalled();
    expect(engine.send).not.toHaveBeenCalled();

    // Looking at them changed neither which images go nor their order.
    await user.click(sendButton());
    await waitFor(() => {
      expect(engine.send).toHaveBeenCalledExactlyOnceWith(
        10n,
        "keep this draft",
        undefined,
        sentWith([idOf(1), idOf(2), idOf(3)]),
      );
    });
  });

  it("offers no way to others for the only image of a draft", async () => {
    const { user } = show();
    await user.upload(chooser(), png(1));
    await waitFor(() => {
      expect(removers()).toHaveLength(1);
    });
    await user.click(preview(1));
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveFocus();
    expect(
      within(dialog).queryByRole("button", { name: /previous|next/iu }),
    ).toBeNull();
    await user.keyboard("{ArrowRight}");
    expect(within(dialog).getByRole("img")).toHaveAttribute("src", sourceOf(1));
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(preview(1)).toHaveFocus();
    });
  });

  it("takes files with their text beside images, six together", async () => {
    const uploadFile = vi.fn(() => Promise.resolve("f".repeat(32)));
    const { engine, user } = show({ uploadFile });
    await user.upload(chooser(), [
      png(1),
      new File(["a,b\n1,2\n"], "table.csv"),
    ]);
    const remove = await screen.findByRole("button", {
      name: "Remove table.csv",
    });
    expect(remove.closest("li")).toHaveTextContent("table.csv 8 bytes");
    await user.upload(
      chooser(),
      [2, 3, 4, 5, 6].map((n) => png(n)),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /up to 6 images and files/u,
    );
    expect(removers()).toHaveLength(5);

    await user.click(sendButton());
    await waitFor(() => {
      expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "", undefined, {
        imageIds: [1, 2, 3, 4, 5].map(idOf),
        images: previews(5),
        fileIds: ["f".repeat(32)],
        files: [expect.objectContaining({ name: "table.csv", type: "csv" })],
      });
    });
    expect(screen.queryByRole("list")).toBeNull();
  });

  it("keeps a file whose upload fails, and its text", async () => {
    const uploadFile = vi
      .fn<() => Promise<string>>()
      .mockRejectedValue(new RequestError(413, "payload_too_large"));
    const { engine, user } = show({ uploadFile });
    await user.upload(chooser(), new File(["fn main() {}"], "main.rs"));
    await user.type(field(), "review");
    await waitFor(() => {
      expect(sendButton()).toBeEnabled();
    });
    await user.click(sendButton());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The engine refused an attachment.",
    );
    expect(engine.send).not.toHaveBeenCalled();
    expect(field()).toHaveValue("review");
    expect(
      screen.getByRole("button", { name: "Remove main.rs" }),
    ).toBeEnabled();
  });

  it("takes a file pasted with nothing focused, but not from another field or behind a dialog", async () => {
    show({ uploadFile: vi.fn() });
    const clipboardData = {
      files: [new File(["a"], "a.txt")],
      types: ["Files"],
    };
    const { unmount } = render(<Input aria-label="Other" />);
    expect(
      fireEvent.paste(screen.getByLabelText("Other"), { clipboardData }),
    ).toBe(true);
    unmount();
    const dialog = document.createElement("div");
    dialog.setAttribute("aria-modal", "true");
    document.body.append(dialog);
    expect(fireEvent.paste(document.body, { clipboardData })).toBe(true);
    dialog.remove();
    expect(screen.queryByText("a.txt")).toBeNull();

    expect(fireEvent.paste(document.body, { clipboardData })).toBe(false);
    expect(await screen.findByText("a.txt")).toBeInTheDocument();
    expect(field()).toHaveFocus();
  });

  it("keeps images and a local context command out of chat", async () => {
    const user = userEvent.setup();
    const engine = engineWith({ uploadImage: upload });
    render(
      <Composer engine={engine} bot={bot} turn={0n} contextAccounts={null} />,
    );
    await user.upload(chooser(), png(1));
    await user.type(field(), "/");
    expect(screen.queryByRole("listbox", { name: "Commands" })).toBeNull();
    await user.keyboard("compact{Enter}");
    expect(
      await screen.findByText(
        "A command takes no attachments. Remove them or the command.",
      ),
    ).toBeVisible();
    expect(sendButton()).toBeDisabled();
    expect(engine.send).not.toHaveBeenCalled();
    expect(field()).toHaveValue("/compact");
    expect(preview(1)).toBeInTheDocument();
  });

  it("holds back a command with images", async () => {
    const { engine, user } = show();
    await user.upload(chooser(), png(1));
    await user.type(field(), "/run printf x{Enter}");
    expect(
      await screen.findByText(
        "A command takes no attachments. Remove them or the command.",
      ),
    ).not.toHaveClass("sr-only");
    expect(sendButton()).toBeDisabled();
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("offers Send instead of Stop for images without text, until they are removed", async () => {
    const { engine, user } = show({}, 7n);
    const stop = () => screen.queryByRole("button", { name: "Stop the reply" });
    expect(stop()).toBeEnabled();

    // Also while the image is still being read.
    fireEvent.paste(field(), {
      clipboardData: { files: [png(1)], types: ["Files"] },
    });
    expect(sendButton()).toBeDisabled();
    expect(stop()).toBeNull();
    await waitFor(() => {
      expect(sendButton()).toBeEnabled();
    });
    expect(stop()).toBeNull();

    await user.click(screen.getByRole("button", { name: "Remove image 1" }));
    expect(stop()).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Send message" })).toBeNull();

    await user.upload(chooser(), png(2));
    await waitFor(() => {
      expect(sendButton()).toBeEnabled();
    });
    await user.click(sendButton());
    await waitFor(() => {
      expect(engine.send).toHaveBeenCalledExactlyOnceWith(
        10n,
        "",
        undefined,
        sentWith([idOf(2)]),
      );
    });
    expect(engine.cancel).not.toHaveBeenCalled();
  });

  it("offers what the engine takes: nothing, images alone, or files too", () => {
    const { unmount } = render(
      <Composer engine={engineWith()} bot={bot} turn={0n} />,
    );
    expect(screen.queryByRole("button", { name: /^Attach/u })).toBeNull();
    expect(document.querySelector("input[type=file]")).toBeNull();
    unmount();
    show();
    expect(
      screen.getByRole("button", { name: "Attach images" }),
    ).toBeInTheDocument();
    expect(chooser()).toHaveAttribute("accept", "image/*");
    cleanup();
    show({ uploadFile: vi.fn() });
    expect(
      screen.getByRole("button", { name: "Attach files" }),
    ).toBeInTheDocument();
    expect(chooser()).not.toHaveAttribute("accept");
  });
});

describe("Composer command suggestions", () => {
  const commands = () => screen.queryByRole("listbox", { name: "Commands" });

  it("completes a node command with Tab before starting a new chat", async () => {
    const user = userEvent.setup();
    const onSend = vi.fn();
    render(
      <Composer
        engine={engineWith()}
        bot={bot}
        turn={0n}
        onSend={onSend}
        large
      />,
    );
    const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
      name: "Message",
    });

    await user.type(field, "/co");
    const list = screen.getByRole("listbox", { name: "Commands" });
    expect(within(list).getByRole("option")).toHaveAccessibleName(
      /\/computer/u,
    );
    await user.clear(field);
    await user.type(field, "/w{Tab}");
    expect(marked(field)).toBe("/write |");
    expect(field).toHaveFocus();
    expect(commands()).toBeNull();
    expect(onSend).not.toHaveBeenCalled();
    await user.keyboard("notes.txt hi{Enter}");
    expect(onSend).toHaveBeenCalledExactlyOnceWith(
      "/write notes.txt hi",
      undefined,
    );
  });

  it("dismisses with Escape without stopping a reply and leaves Shift+Enter alone", async () => {
    const { engine, field, user } = setup(7n);
    await user.type(field, "/");
    expect(commands()).toBeVisible();
    await user.keyboard("{Escape}");
    expect(commands()).toBeNull();
    expect(field).toHaveValue("/");
    expect(engine.cancel).not.toHaveBeenCalled();
    await user.keyboard("r");
    expect(commands()).toBeVisible();
    await user.keyboard("{Shift>}{Enter}{/Shift}");
    expect(field).toHaveValue("/r\n");
    expect(commands()).toBeNull();
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("does not replace text while editing a prefix or typing prose, paths or arguments", async () => {
    const { engine, field, user } = setup();
    await user.type(field, "/re");
    expect(commands()).toBeVisible();
    await user.keyboard("{ArrowLeft}");
    expect(commands()).toBeNull();
    await user.clear(field);
    await user.type(field, "/read /r");
    expect(commands()).toBeNull();
    await user.clear(field);
    await user.type(field, "/usr/bin");
    expect(commands()).toBeNull();
    await user.clear(field);
    await user.type(field, "what is /r");
    expect(commands()).toBeNull();
    await user.keyboard("{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "what is /r");
  });

  it("leaves candidate navigation and confirmation to the input method", async () => {
    const { engine, field, user } = setup();
    await user.type(field, "/r");
    expect(commands()).toBeVisible();
    fireEvent.compositionStart(field);
    for (const key of ["ArrowDown", "Enter"]) {
      expect(fireEvent.keyDown(field, { key, isComposing: true })).toBe(true);
    }
    fireEvent.compositionEnd(field);
    expect(field).toHaveValue("/r");
    expect(engine.send).not.toHaveBeenCalled();
  });
});

describe("Composer context commands", () => {
  it("inspects and compacts only the pinned account, without posting either command", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    const requests: unknown[] = [];
    const compactions: unknown[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (typeof init.body !== "string") throw new Error("expected JSON");
      const body = JSON.parse(init.body) as unknown;
      requests.push(body);
      if (path === "/api/chat/compact") compactions.push(body);
      const compacted = compactions.length > 0;
      return Promise.resolve(
        Response.json({
          account_id: 5,
          used_tokens: 30,
          window_tokens: 150,
          compact_count: compacted ? 1 : 0,
          compact_kind: compacted ? "summary" : null,
          compact_at_ms: null,
          before_tokens: null,
          auto_compact: true,
          keep_warm: false,
          recall: true,
          status: compacted ? "ready" : "idle",
          can_compact: !compacted,
        }),
      );
    });
    const drafts = new Map<bigint, string>();
    const contextAccounts = new Map([
      [5, "Claude Code account Home"],
      [7, "Codex account Work"],
    ]);
    const view = (accountId: number) => (
      <Composer
        engine={engine}
        bot={bot}
        turn={0n}
        drafts={drafts}
        contextAccounts={contextAccounts}
        override={{ provider: "claude", model: "", accountId }}
      />
    );
    const { rerender } = render(view(5));
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, " /context {Enter}");
    expect(await screen.findByText("Claude Code account Home")).toBeVisible();
    expect(compactions).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Close" }));

    await user.type(field, " /co");
    const list = screen.getByRole("listbox", { name: "Commands" });
    const [context, compact, computer] = within(list).getAllByRole("option");
    expect(context).toHaveAccessibleName(/\/context/u);
    expect(compact).toHaveAccessibleName(/\/compact/u);
    expect(computer).toHaveAccessibleName(/\/computer/u);
    expect(field).toHaveAttribute("aria-controls", list.id);
    expect(field).toHaveAttribute("aria-activedescendant", context?.id);
    await user.keyboard("{ArrowUp}");
    expect(field).toHaveAttribute("aria-activedescendant", computer?.id);
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(field).toHaveAttribute("aria-activedescendant", compact?.id);
    await user.keyboard("{Enter}");
    expect(field).toHaveValue(" /compact");
    expect(screen.queryByRole("listbox", { name: "Commands" })).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(compactions).toEqual([]);
    expect(engine.send).not.toHaveBeenCalled();

    await user.keyboard("{Enter}");
    expect(
      await screen.findByText(/ready for your next message/u),
    ).toBeVisible();
    expect(engine.send).not.toHaveBeenCalled();
    expect(field).toHaveValue("");
    expect(drafts.has(bot.sessionId)).toBe(false);
    expect(compactions).toEqual([{ session_id: 10, account_id: 5 }]);
    for (const body of requests)
      expect(body).toEqual({ session_id: 10, account_id: 5 });
    // A stale reply naming account 5 must not be shown or enable a write for 7.
    rerender(view(7));
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.type(field, "/context{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /could not load context/i,
    );
    expect(screen.queryByText("Claude Code account Home")).toBeNull();
    expect(screen.queryByRole("button", { name: "Compact now" })).toBeNull();
  });

  it("keeps ordinary text and first messages out of the command path", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    const onSend = vi.fn();
    const { rerender } = render(
      <Composer engine={engine} bot={bot} turn={0n} contextAccounts={null} />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "/compact this paragraph{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      10n,
      "/compact this paragraph",
    );
    rerender(
      <Composer engine={engine} bot={bot} turn={0n} onSend={onSend} large />,
    );
    await user.type(field, "/context{Enter}");
    expect(onSend).toHaveBeenCalledExactlyOnceWith("/context", undefined);
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("Composer sending", () => {
  it("taps once for a message the engine took, never for one refused or handed on", async () => {
    vi.mocked(haptic).mockClear();
    const send = vi.fn(() => false);
    const onSend = vi.fn();
    const engine = engineWith({ send });
    const { rerender } = render(
      <Composer engine={engine} bot={bot} turn={0n} />,
    );
    const user = userEvent.setup();
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "hello{Enter}");
    expect(send).toHaveBeenCalledOnce();
    expect(haptic).not.toHaveBeenCalled();

    send.mockReturnValue(true);
    // The second Enter finds the field empty.
    await user.type(field, "{Enter}{Enter}");
    expect(send).toHaveBeenCalledTimes(2);
    expect(haptic).toHaveBeenCalledExactlyOnceWith("impact");

    // A new chat's message is not sent until its chat exists.
    rerender(<Composer engine={engine} bot={bot} turn={0n} onSend={onSend} />);
    await user.type(field, "first{Enter}");
    expect(onSend).toHaveBeenCalledOnce();
    expect(haptic).toHaveBeenCalledOnce();
  });

  it("sends on Enter, adds a line on Shift+Enter, and labels the key Send", async () => {
    const { engine, field, user } = setup();
    expect(field).toHaveAttribute("enterkeyhint", "send");
    await user.type(field, "one{Shift>}{Enter}{/Shift}two{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "one\ntwo");
    expect(field).toHaveValue("");
  });

  describe("on an iPhone or iPad", () => {
    beforeEach(() => {
      vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X)",
      );
    });

    it.each([
      ["a chat", false],
      ["a new chat", true],
    ])(
      "breaks the line on Enter in %s, and sends by the button",
      async (_, large) => {
        const engine = engineWith();
        render(<Composer engine={engine} bot={bot} turn={0n} large={large} />);
        const user = userEvent.setup();
        const field = screen.getByRole("textbox", { name: "Message" });
        expect(field).toHaveAttribute("enterkeyhint", "enter");
        await user.type(field, "one{Enter}two");
        expect(field).toHaveValue("one\ntwo");
        expect(engine.send).not.toHaveBeenCalled();
        await user.click(screen.getByRole("button", { name: "Send message" }));
        expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "one\ntwo");
      },
    );

    it("leaves every Enter around a composition to the browser", () => {
      const { engine, field } = setup();
      field.focus();
      fireEvent.compositionStart(field);
      fireEvent.change(field, { target: { value: "안녕" } });
      expect(
        fireEvent.keyDown(field, { key: "Enter", isComposing: true }),
      ).toBe(true);
      fireEvent.compositionEnd(field, { data: "안녕" });
      fireEvent.keyUp(field, { key: "Enter" });
      expect(fireEvent.keyDown(field, { key: "Enter" })).toBe(true);
      fireEvent.keyUp(field, { key: "Enter" });
      expect(engine.send).not.toHaveBeenCalled();
    });

    it("sends with the keys only an attached keyboard has", async () => {
      const { engine, field, user } = setup();
      await user.type(field, "hello{Meta>}{Enter}{/Meta}");
      expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "hello");
    });
  });

  it("treats an iPad that calls itself a Macintosh alike", () => {
    macUserAgent();
    Object.defineProperty(navigator, "maxTouchPoints", {
      value: 5,
      configurable: true,
    });
    try {
      const { engine, field } = setup();
      fireEvent.change(field, { target: { value: "hello" } });
      expect(fireEvent.keyDown(field, { key: "Enter" })).toBe(true);
      expect(engine.send).not.toHaveBeenCalled();
    } finally {
      Reflect.deleteProperty(navigator, "maxTouchPoints");
    }
  });

  it("leaves Chromium's composing Enter to the input method, then sends on the real Enter", () => {
    const { engine, field } = setup();
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    expect(fireEvent.keyDown(field, { key: "Enter", isComposing: true })).toBe(
      true,
    );
    fireEvent.compositionEnd(field, { data: "안녕" });
    expect(engine.send).not.toHaveBeenCalled();
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "안녕");
  });

  it("sends once when Mac Chromium commits Hangul on Enter without a second keydown", () => {
    macUserAgent();
    const { engine, field } = setup();
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    fireEvent.compositionEnd(field, { data: "안녕" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "안녕");
  });

  it("sends once when Mac WebKit ends committed Hangul before Enter keydown", () => {
    macUserAgent();
    const { engine, field } = setup();
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    fireEvent.compositionEnd(field, { data: "안녕" });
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

  it("sends a follow-on Enter exactly once even when the engine refuses it", () => {
    macUserAgent();
    const send = vi.fn(() => false);
    const engine = engineWith({ send });
    render(<Composer engine={engine} bot={bot} turn={0n} />);
    const field = screen.getByRole("textbox", { name: "Message" });
    field.focus();
    fireEvent.change(field, { target: { value: "안녕" } });
    fireEvent.compositionStart(field);
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    fireEvent.compositionEnd(field, { data: "안녕" });
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(send).toHaveBeenCalledExactlyOnceWith(10n, "안녕");
  });

  it("does not send a non-Korean candidate commit followed by Enter on desktop Mac", () => {
    macUserAgent();
    const { engine, field } = setup();
    field.focus();
    fireEvent.change(field, { target: { value: "かな" } });
    fireEvent.compositionStart(field);
    fireEvent.compositionEnd(field, { data: "かな" });
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(engine.send).not.toHaveBeenCalled();
    expect(field).toHaveValue("かな");
  });

  it("does not send on Shift+Enter or blur", () => {
    macUserAgent();
    const { engine, field } = setup();
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    fireEvent.compositionEnd(field, { data: "안녕" });
    fireEvent.keyDown(field, { key: "Enter", shiftKey: true });
    fireEvent.keyUp(field, { key: "Enter", shiftKey: true });
    expect(engine.send).not.toHaveBeenCalled();

    fireEvent.compositionStart(field);
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    fireEvent.compositionEnd(field, { data: "안녕" });
    fireEvent.blur(field);
    fireEvent.keyUp(field, { key: "Enter" });
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("confirms an inline Korean IME mention before a later Enter selects it", () => {
    const engine = engineWith();
    render(
      <Composer
        engine={engine}
        bot={bot}
        participants={[scout, { id: 4, name: "테스트", label: "테스트" }]}
        turn={0n}
      />,
    );
    const field = screen.getByRole<HTMLTextAreaElement>("textbox");
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "앞@텟 뒤" } });
    field.setSelectionRange(3, 3);
    fireEvent.select(field);
    expect(screen.getByRole("option", { name: "테스트" })).toBeVisible();
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    fireEvent.compositionEnd(field, { data: "테" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(field).toHaveValue("앞@텟 뒤");
    expect(engine.send).not.toHaveBeenCalled();
    fireEvent.keyDown(field, { key: "Enter" });
    expect(marked(field)).toBe("앞@테스트 |뒤");
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("allows an explicit inline mention pick during Korean composition without sending", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    render(
      <Composer
        engine={engine}
        bot={bot}
        participants={[scout, { id: 4, name: "테스트", label: "테스트" }]}
        turn={0n}
      />,
    );
    const field = screen.getByRole<HTMLTextAreaElement>("textbox");
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "앞@텟 뒤" } });
    field.setSelectionRange(3, 3);
    fireEvent.select(field);
    await user.click(screen.getByRole("option", { name: "테스트" }));
    expect(marked(field)).toBe("앞@테스트 |뒤");
    expect(engine.send).not.toHaveBeenCalled();
    expect(field).toHaveFocus();
  });

  it("uses Enter after committed Hangul to select an active mention, not send", () => {
    macUserAgent();
    const send = vi.fn(() => true);
    render(
      <Composer
        engine={engineWith({ send })}
        bot={bot}
        participants={[scout, ada, { id: 4, name: "안녕", label: "안녕" }]}
        turn={0n}
      />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    field.focus();
    fireEvent.change(field, { target: { value: "@안" } });
    fireEvent.compositionStart(field);
    fireEvent.compositionEnd(field, { data: "안" });
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(send).not.toHaveBeenCalled();
    expect(field).toHaveValue("@안녕 ");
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

  it("offers Stop only while a reply is open and nothing is written", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    const { rerender } = render(
      <Composer engine={engine} bot={bot} turn={0n} />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    const send = () => screen.queryByRole("button", { name: "Send message" });
    const stop = () => screen.queryByRole("button", { name: "Stop the reply" });
    expect(send()).toBeDisabled();
    expect(stop()).toBeNull();

    rerender(<Composer engine={engine} bot={bot} turn={7n} />);
    expect(stop()).toBeEnabled();
    expect(send()).toBeNull();

    // Blank text is no message, and Enter never stops a reply.
    await user.type(field, "  {Shift>}{Enter}{/Shift} {Enter}");
    expect(field).toHaveValue("  \n ");
    expect(stop()).toBeEnabled();
    expect(send()).toBeNull();

    await user.type(field, "x");
    expect(send()).toBeEnabled();
    expect(stop()).toBeNull();

    await user.clear(field);
    await user.keyboard("{Enter}");
    expect(stop()).toBeEnabled();
    expect(send()).toBeNull();

    rerender(<Composer engine={engine} bot={bot} turn={0n} />);
    expect(send()).toBeDisabled();
    expect(stop()).toBeNull();
    expect(engine.send).not.toHaveBeenCalled();
    expect(engine.cancel).not.toHaveBeenCalled();
  });

  it("stops from a draft by the shortcut, once, and only in sight", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    const { rerender } = render(
      <Composer engine={engine} bot={bot} turn={7n} visible={false} />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    expect(
      screen.getByRole("button", { name: "Stop the reply" }),
    ).toHaveAttribute("aria-keyshortcuts", "Control+.");
    await user.type(field, "next");
    await user.keyboard("{Control>}.{/Control}");
    expect(engine.cancel).not.toHaveBeenCalled();

    rerender(<Composer engine={engine} bot={bot} turn={7n} />);
    await user.keyboard("{Control>}..{/Control}");
    expect(engine.cancel).toHaveBeenCalledExactlyOnceWith(10n, 7n);
    expect(field).toHaveValue("next");
  });

  it("keeps focus in the field on Send and Stop, and never takes it there", async () => {
    const { engine, field, user } = setup(7n);
    await user.type(field, "first");
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "first");
    expect(field).toHaveFocus();
    await pressTwice(
      user,
      screen.getByRole("button", { name: "Stop the reply" }),
    );
    expect(engine.cancel).toHaveBeenCalledExactlyOnceWith(10n, 7n);
    expect(field).toHaveFocus();
    await user.type(field, "second");
    await user.click(document.body);
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenLastCalledWith(10n, "second");
    expect(field).not.toHaveFocus();
  });

  it("stops on the second press of Stop, never for a reply that came meanwhile", async () => {
    const user = userEvent.setup();
    const engine = engineWith();
    const { rerender } = render(
      <Composer engine={engine} bot={bot} turn={7n} />,
    );
    const stop = screen.getByRole("button", { name: "Stop the reply" });
    await user.click(stop);
    expect(stop).toHaveAccessibleName("Confirm: Stop the reply");
    rerender(<Composer engine={engine} bot={bot} turn={8n} />);
    expect(stop).toHaveAccessibleName("Stop the reply");
    await pressTwice(user, stop);
    expect(engine.cancel).toHaveBeenCalledExactlyOnceWith(10n, 8n);
  });

  it("does not stop the reply on a double click on Send", async () => {
    const { engine, field, user } = setup(7n);
    await user.type(field, "first");
    await user.dblClick(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(10n, "first");
    expect(engine.cancel).not.toHaveBeenCalled();
    expect(
      screen.getByRole("button", { name: "Stop the reply" }),
    ).toBeInTheDocument();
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
