import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QuoteIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  addMenuActions,
  Button,
  ContextMenu,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
  Input,
  useQuickActions,
  useWorkspaceShortcut,
} from "./index";

/** The menu's items, or null while it is closed. */
function items(): (string | null)[] | null {
  const menu = screen.queryByRole("menu");
  return (
    menu &&
    Array.from(
      menu.querySelectorAll('[role="menuitem"]'),
      // Without the keys at its end.
      (item) => item.childNodes[1]?.textContent ?? null,
    )
  );
}

function show(children: ReactNode) {
  return render(
    <>
      {children}
      <ContextMenu />
    </>,
  );
}

/** A right click; false if the browser's menu is kept from opening. */
function rightClick(target: Element, init: MouseEventInit = {}): boolean {
  fireEvent.pointerDown(target, { button: 2, pointerType: "mouse", ...init });
  return fireEvent.contextMenu(target, { button: 2, ...init });
}

function choose(name: string): void {
  fireEvent.click(screen.getByRole("menuitem", { name }));
}

function Message({ children }: { readonly children: ReactNode }) {
  const { open, menu } = useQuickActions();
  const actions = () => [
    { label: "Quote reply", icon: QuoteIcon, onSelect: vi.fn() },
  ];
  return (
    <>
      <div
        tabIndex={0}
        onContextMenu={(event) => {
          open(event, actions);
        }}
        onKeyDown={(event) => {
          open(event, actions);
        }}
      >
        {children}
      </div>
      {menu}
    </>
  );
}

function Draft({
  kind,
  secret = false,
  start = "",
}: {
  readonly kind?: "password";
  readonly secret?: boolean;
  readonly start?: string;
}) {
  const [text, setText] = useState(start);
  return (
    <>
      <Input
        aria-label="Field"
        type={kind}
        data-secret={secret ? "" : undefined}
        maxLength={12}
        value={text}
        onChange={(event) => {
          setText(event.currentTarget.value);
        }}
      />
      <p data-testid="state">{text}</p>
    </>
  );
}

const field = () => screen.getByLabelText<HTMLInputElement>("Field");

/** A clipboard that holds `text`, with the events jsdom does not have. */
function withClipboard(text: string) {
  vi.stubGlobal(
    "DataTransfer",
    class {
      readonly #data = new Map<string, string>();
      setData(type: string, value: string) {
        this.#data.set(type, value);
      }
      getData(type: string) {
        return this.#data.get(type) ?? "";
      }
    },
  );
  vi.stubGlobal(
    "ClipboardEvent",
    class extends Event {
      readonly clipboardData: unknown;
      constructor(type: string, init: ClipboardEventInit) {
        super(type, init);
        this.clipboardData = init.clipboardData;
      }
    },
  );
  vi.stubGlobal("navigator", {
    userAgent: "",
    clipboard: { readText: () => Promise.resolve(text) },
  });
}

afterEach(() => {
  vi.unstubAllGlobals();
  document.getSelection()?.removeAllRanges();
});

describe("a right click", () => {
  it("offers on an empty place what the workspace does now", () => {
    const newChat = vi.fn();
    function Workspace() {
      useWorkspaceShortcut("newChat", newChat);
      useWorkspaceShortcut("settings", vi.fn());
      useWorkspaceShortcut("inbox", null);
      return <main>Nothing here</main>;
    }
    show(<Workspace />);
    expect(rightClick(screen.getByText("Nothing here"))).toBe(false);
    expect(items()).toEqual(["New chat", "Open Settings"]);
    const item = screen.getByRole("menuitem", { name: "New chat" });
    expect(item).toHaveAccessibleDescription("Ctrl+N / Ctrl+Shift+O");
    fireEvent.click(item);
    expect(newChat).toHaveBeenCalledOnce();
    expect(items()).toBeNull();
  });

  it("offers to reload where there is no workspace", () => {
    show(<main>Pair</main>);
    expect(rightClick(screen.getByText("Pair"))).toBe(false);
    expect(items()).toEqual(["Reload"]);
  });

  it("offers a link first in a message, and follows it as a click does", async () => {
    const user = userEvent.setup();
    const follow = vi.fn((event: { preventDefault: () => void }) => {
      event.preventDefault();
    });
    show(
      <Message>
        See{" "}
        <a href="https://example.com/a" onClick={follow}>
          this
        </a>{" "}
        or <a href="mailto:ada@example.com?subject=Hi">Ada</a>
      </Message>,
    );
    const link = screen.getByRole("link", { name: "this" });
    expect(rightClick(link)).toBe(false);
    expect(screen.getAllByRole("menu")).toHaveLength(1);
    expect(items()).toEqual(["Open link", "Copy link address", "Quote reply"]);
    choose("Open link");
    expect(follow).toHaveBeenCalledOnce();

    rightClick(screen.getByRole("link", { name: "Ada" }));
    await user.click(
      screen.getByRole("menuitem", { name: "Copy email address" }),
    );
    await expect(navigator.clipboard.readText()).resolves.toBe(
      "ada@example.com",
    );

    link.focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(items()).toEqual(["Open link", "Copy link address", "Quote reply"]);
    await user.keyboard("{Escape}");
    expect(link).toHaveFocus();
  });

  it("copies the selected text under it, but not one it dropped", () => {
    show(
      <>
        <p>chosen words</p>
        <p>others</p>
      </>,
    );
    const chosen = screen.getByText("chosen words");
    document.getSelection()?.selectAllChildren(chosen);
    rightClick(chosen);
    expect(items()).toEqual(["Copy"]);
    fireEvent.keyDown(document.body, { key: "Escape" });

    fireEvent.pointerDown(chosen, { button: 2 });
    document.getSelection()?.selectAllChildren(screen.getByText("others"));
    fireEvent.contextMenu(screen.getByText("others"));
    expect(items()).toEqual(["Reload"]);
  });

  it("copies code and tables as text", async () => {
    const user = userEvent.setup();
    show(
      <>
        <pre>
          <code>{"a\n  b"}</code>
        </pre>
        <table>
          <tbody>
            <tr>
              <th>Name</th>
              <td>Ada{"\n"} L.</td>
            </tr>
            <tr>
              <th>Age</th>
              <td>36</td>
            </tr>
          </tbody>
        </table>
      </>,
    );
    rightClick(screen.getByText(/^a/u));
    await user.click(screen.getByRole("menuitem", { name: "Copy code" }));
    await expect(navigator.clipboard.readText()).resolves.toBe("a\n  b");
    rightClick(screen.getByText("36"));
    await user.click(screen.getByRole("menuitem", { name: "Copy table" }));
    await expect(navigator.clipboard.readText()).resolves.toBe(
      "Name\tAda L.\nAge\t36",
    );
  });

  it("offers pictures that are content, and saving them only in a browser", () => {
    const open = vi.fn();
    show(
      <>
        <Button aria-label="Open image 1" onClick={open}>
          <img src="data:image/png;base64,AA==" alt="" data-picture="" />
        </Button>
        <img src="data:image/png;base64,AA==" alt="" data-testid="avatar" />
      </>,
    );
    const picture = screen.getByRole("button").firstElementChild;
    if (picture === null) throw new Error("no picture");
    rightClick(picture);
    expect(items()).toEqual(["Save image", "Open image"]);
    choose("Open image");
    expect(open).toHaveBeenCalledOnce();
    vi.stubGlobal("isTauri", true);
    rightClick(picture);
    expect(items()).toEqual(["Open image"]);
    fireEvent.keyDown(document.body, { key: "Escape" });
    rightClick(screen.getByTestId("avatar"));
    expect(items()).toEqual(["Reload"]);
  });

  it("stays with what already took it, such as a remote screen", () => {
    show(
      <canvas
        data-testid="screen"
        onContextMenu={(event) => {
          event.preventDefault();
        }}
      />,
    );
    rightClick(screen.getByTestId("screen"));
    expect(items()).toBeNull();
  });

  it("with Shift is the browser's in a browser, never in the app", () => {
    show(<Message>Hello</Message>);
    const message = screen.getByText("Hello");
    expect(rightClick(message, { shiftKey: true })).toBe(true);
    expect(items()).toBeNull();
    vi.stubGlobal("isTauri", true);
    expect(rightClick(message, { shiftKey: true })).toBe(false);
    expect(items()).toEqual(["Quote reply"]);
  });

  it("shows what an ancestor adds", () => {
    const add = vi.fn();
    show(
      <section
        onContextMenu={(event) => {
          addMenuActions(event, () => [
            { label: "Rename", icon: QuoteIcon, onSelect: add },
          ]);
        }}
      >
        <h2>Title</h2>
      </section>,
    );
    rightClick(screen.getByText("Title"));
    expect(items()).toEqual(["Rename"]);
    choose("Rename");
    expect(add).toHaveBeenCalledOnce();
  });
});

describe("a long press that the browser reports", () => {
  it("opens on a link only, and leaves text and fields to the phone", () => {
    show(
      <>
        <p>words</p>
        <a href="/chats/1">chat</a>
        <Draft />
      </>,
    );
    const press = (target: Element) => {
      fireEvent.pointerDown(target, { pointerType: "touch" });
      return fireEvent.contextMenu(target);
    };
    expect(press(screen.getByText("words"))).toBe(true);
    expect(press(field())).toBe(true);
    expect(items()).toBeNull();
    expect(press(screen.getByRole("link"))).toBe(false);
    expect(items()).toEqual(["Open link", "Copy link address"]);
  });
});

describe("the menu of a field", () => {
  it.each([
    ["a password", <Draft key="0" kind="password" start="hunter2" />],
    ["a secret that shows", <Draft key="1" secret start="hunter2" />],
  ])("never copies from %s", (_name, draft) => {
    show(draft);
    field().focus();
    field().select();
    rightClick(field());
    expect(items()).toEqual(["Paste", "Select all"]);
  });

  it("puts the pasted text at the selection, within the limit, for React too", async () => {
    withClipboard("brave\nnew world");
    show(<Draft start="hello you" />);
    field().focus();
    field().setSelectionRange(6, 9);
    rightClick(field());
    expect(items()).toEqual(["Cut", "Copy", "Paste", "Select all"]);
    // The selection stays in sight.
    expect(field()).toHaveFocus();
    choose("Paste");
    await waitFor(() => {
      expect(screen.getByTestId("state")).toHaveTextContent("hello brave");
    });
    expect(field()).toHaveValue("hello brave ");
    expect(field()).toHaveProperty("selectionStart", 12);
  });

  it("lets the field take the paste itself", async () => {
    withClipboard("picture");
    const taken = vi.fn();
    show(
      <div
        onPaste={(event) => {
          event.preventDefault();
          taken(event.clipboardData.getData("text/plain"));
        }}
      >
        <Draft />
      </div>,
    );
    rightClick(field());
    choose("Paste");
    await waitFor(() => {
      expect(taken).toHaveBeenCalledExactlyOnceWith("picture");
    });
    expect(field()).toHaveValue("");
  });

  it.each([
    ["", "Press Ctrl+V to paste."],
    ["Mozilla/5.0 (Macintosh)", "Press ⌘V to paste."],
  ])(
    "names the keys where the page may not read the clipboard (%s)",
    async (userAgent, hint) => {
      vi.stubGlobal("navigator", { userAgent, clipboard: undefined });
      show(<Draft start="kept" />);
      rightClick(field());
      choose("Paste");
      expect(await screen.findByText(hint)).toBeInTheDocument();
      expect(field()).toHaveFocus();
      expect(field()).toHaveValue("kept");
    },
  );

  it("cuts what is selected", async () => {
    const user = userEvent.setup();
    show(<Draft start="hello you" />);
    field().focus();
    field().setSelectionRange(5, 9);
    rightClick(field());
    await user.click(screen.getByRole("menuitem", { name: "Cut" }));
    await waitFor(() => {
      expect(field()).toHaveValue("hello");
    });
    await expect(navigator.clipboard.readText()).resolves.toBe(" you");
  });

  it("does not tell the field that a menu key took its focus", async () => {
    const user = userEvent.setup();
    const left = vi.fn();
    show(
      <div onBlur={left}>
        <Draft start="name" />
      </div>,
    );
    field().focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(screen.getByRole("menuitem", { name: "Paste" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(field()).toHaveFocus();
    expect(left).not.toHaveBeenCalled();
    act(() => {
      field().blur();
    });
    expect(left).toHaveBeenCalledOnce();
  });
});

describe("in a dialog", () => {
  function open() {
    show(
      <Dialog defaultOpen>
        <DialogContent>
          <DialogTitle>Rename</DialogTitle>
          <DialogDescription>Choose a name.</DialogDescription>
          <Draft start="Ada" />
        </DialogContent>
      </Dialog>,
    );
    return screen.getByRole("dialog");
  }

  it("opens inside it, and closes alone on Escape and a press outside", () => {
    const dialog = open();
    rightClick(field());
    expect(dialog).toContainElement(screen.getByRole("menu"));
    fireEvent.keyDown(document.activeElement ?? document.body, {
      key: "Escape",
    });
    expect(items()).toBeNull();
    expect(dialog).toBeInTheDocument();

    rightClick(screen.getByText("Choose a name."));
    expect(items()).toEqual(["Close"]);
    const scrim = dialog.parentElement ?? document.body;
    fireEvent.pointerDown(scrim);
    fireEvent.click(scrim);
    expect(items()).toBeNull();
    expect(dialog).toBeInTheDocument();
  });

  it("closes the dialog on request", () => {
    open();
    rightClick(screen.getByText("Choose a name."));
    choose("Close");
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
