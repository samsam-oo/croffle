import {
  createEvent,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, {
  PointerEventsCheckLevel,
} from "@testing-library/user-event";
import { CopyIcon, QuoteIcon } from "lucide-react";
import { useRef, useState } from "react";
import { describe, expect, it, onTestFinished, vi } from "vitest";

import { stubExits } from "../test/exits";
import {
  Badge,
  BottomSheetContent,
  Button,
  Checkbox,
  cn,
  Dialog,
  DialogBody,
  DialogCancel,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogExit,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Input,
  Textarea,
  useQuickActions,
  type QuickAction,
} from "./index";

describe("cn", () => {
  it("lets later classes of the same token scale win", () => {
    expect(cn("z-base", "z-modal")).toBe("z-modal");
    expect(cn("shadow-sm", "shadow-md")).toBe("shadow-md");
    expect(cn("ease-standard", "ease-exit")).toBe("ease-exit");
    expect(cn("justify-center", "justify-start")).toBe("justify-start");
  });

  it("keeps token colors and font sizes apart", () => {
    expect(cn("text-sm text-foreground", "text-base")).toBe(
      "text-foreground text-base",
    );
    expect(cn("text-muted-foreground", "text-foreground")).toBe(
      "text-foreground",
    );
    expect(cn("font-mono font-medium", "font-semibold")).toBe(
      "font-mono font-semibold",
    );
  });
});

describe("Button", () => {
  it("does not submit forms unless asked to", async () => {
    const onSubmit = vi.fn();
    render(
      <form
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit();
        }}
      >
        <Button>Plain</Button>
        <Button type="submit">Send</Button>
      </form>,
    );

    await userEvent.click(screen.getByRole("button", { name: "Plain" }));
    expect(onSubmit).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole("button", { name: "Send" }));
    expect(onSubmit).toHaveBeenCalledOnce();
  });

  it("ignores clicks while disabled", async () => {
    const onClick = vi.fn();
    render(
      <Button disabled onClick={onClick}>
        Busy
      </Button>,
    );

    await userEvent.click(screen.getByRole("button", { name: "Busy" }));
    expect(onClick).not.toHaveBeenCalled();
  });
});

describe("Badge", () => {
  it("hides the decorative status dot from assistive technology", () => {
    render(
      <Badge variant="working" dot>
        Working
      </Badge>,
    );

    const badge = screen.getByText("Working");
    const dot = badge.querySelector('[data-slot="badge-dot"]');
    expect(dot).toHaveAttribute("aria-hidden", "true");
    expect(badge).toHaveTextContent(/^Working$/);
  });
});

function ScopeCheckbox({
  label = "View screen",
  disabled = false,
}: {
  label?: string;
  disabled?: boolean;
}) {
  const [checked, setChecked] = useState(false);
  return (
    <Checkbox
      checked={checked}
      onCheckedChange={setChecked}
      label={label}
      disabled={disabled}
    />
  );
}

describe("Checkbox", () => {
  it("is a labelled checkbox that toggles by click and Space", async () => {
    const user = userEvent.setup();
    render(<ScopeCheckbox />);
    const checkbox = screen.getByRole("checkbox", { name: "View screen" });
    expect(checkbox).not.toBeChecked();

    await user.click(checkbox);
    expect(checkbox).toBeChecked();

    await user.keyboard(" ");
    expect(checkbox).toHaveFocus();
    expect(checkbox).not.toBeChecked();
  });

  it("stays controlled by its owner", async () => {
    const user = userEvent.setup();
    const onCheckedChange = vi.fn();
    render(
      <Checkbox
        checked
        onCheckedChange={onCheckedChange}
        label="Run commands"
      />,
    );
    const checkbox = screen.getByRole("checkbox", { name: "Run commands" });

    await user.click(checkbox);

    expect(onCheckedChange).toHaveBeenCalledExactlyOnceWith(false);
    expect(checkbox).toBeChecked();
  });

  it("ignores input while disabled and does not submit forms", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    render(
      <form
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit();
        }}
      >
        <ScopeCheckbox label="Control screen" disabled />
        <ScopeCheckbox />
      </form>,
    );
    const disabled = screen.getByRole("checkbox", { name: "Control screen" });
    const enabled = screen.getByRole("checkbox", { name: "View screen" });

    await user.click(disabled);
    expect(disabled).toBeDisabled();
    expect(disabled).not.toBeChecked();

    await user.click(enabled);
    expect(enabled).toBeChecked();
    expect(onSubmit).not.toHaveBeenCalled();
  });
});

describe("Textarea", () => {
  it("keeps the room around it while it measures its lines", () => {
    vi.spyOn(CSS, "supports").mockReturnValue(false);
    const heights: string[] = [];
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(
      function (this: Element) {
        heights.push(this.parentElement?.style.minHeight ?? "");
        return 60;
      },
    );
    const style = document.createElement("style");
    style.textContent =
      "textarea { line-height: 20px; padding: 0; } p { height: 72px; }";
    document.head.append(style);
    const field = (value: string) => (
      <p>
        <Textarea aria-label="Message" value={value} readOnly />
      </p>
    );
    try {
      const { rerender } = render(field("one"));
      rerender(field("two"));
      const input = screen.getByRole("textbox", { name: "Message" });
      expect(input).toHaveAttribute("rows", "3");
      // A chat above it at its end would move into any room it gave up.
      expect(heights).toEqual(["72px", "72px"]);
      expect(input.parentElement?.style.minHeight).toBe("");
    } finally {
      style.remove();
    }
  });

  it("keeps newlines and respects the length bound", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    render(
      <form
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit();
        }}
      >
        <Textarea aria-label="Message" maxLength={12} />
      </form>,
    );
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "first{Enter}second line");

    expect(field).toHaveValue("first\nsecond");
    expect(onSubmit).not.toHaveBeenCalled();
  });
});

function AboutDialog() {
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button>About</Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>About Croffle</DialogTitle>
          <DialogDescription>Placeholder build.</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="outline">Done</Button>
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

describe("Dialog", () => {
  it("opens as a labelled modal, moves focus in, and returns focus on Escape", async () => {
    const user = userEvent.setup();
    render(<AboutDialog />);
    const trigger = screen.getByRole("button", { name: "About" });

    await user.click(trigger);

    const dialog = screen.getByRole("dialog", { name: "About Croffle" });
    expect(dialog).toHaveAccessibleDescription("Placeholder build.");
    expect(dialog).toContainElement(document.activeElement as HTMLElement);

    await user.keyboard("{Escape}");

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
  });

  it("keeps keyboard focus inside the dialog", async () => {
    const user = userEvent.setup();
    render(<AboutDialog />);

    await user.click(screen.getByRole("button", { name: "About" }));
    const dialog = screen.getByRole("dialog");

    for (let step = 0; step < 4; step += 1) {
      await user.tab();
      expect(dialog).toContainElement(document.activeElement as HTMLElement);
    }
  });

  it("closes on a press on the scrim but not inside the panel", async () => {
    // Radix makes everything outside the dialog pointer-events: none; the
    // scrim opts back in with a class that jsdom does not apply.
    const user = userEvent.setup({
      pointerEventsCheck: PointerEventsCheckLevel.Never,
    });
    render(<AboutDialog />);
    await user.click(screen.getByRole("button", { name: "About" }));
    const dialog = screen.getByRole("dialog");

    await user.click(screen.getByText("Placeholder build."));
    expect(dialog).toBeInTheDocument();

    const scrim = dialog.parentElement;
    if (scrim?.dataset["slot"] !== "dialog-overlay") {
      throw new Error("the dialog panel is not inside its scrim");
    }
    await user.click(scrim);

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("stays open on a press on the window's drag strip", async () => {
    const user = userEvent.setup({
      pointerEventsCheck: PointerEventsCheckLevel.Never,
    });
    render(<AboutDialog />);
    await user.click(screen.getByRole("button", { name: "About" }));
    const dialog = screen.getByRole("dialog");

    const strip = dialog.parentElement?.querySelector(
      "[data-tauri-drag-region]",
    );
    if (!strip) throw new Error("the dialog's scrim has no drag strip");
    await user.click(strip);

    expect(dialog).toBeInTheDocument();
  });

  it("closes from the labelled close button", async () => {
    const user = userEvent.setup();
    render(<AboutDialog />);

    await user.click(screen.getByRole("button", { name: "About" }));
    await user.click(screen.getByRole("button", { name: "Close" }));

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("supports controlled use", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();

    function Controlled() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <Button
            onClick={() => {
              setOpen(true);
            }}
          >
            Open
          </Button>
          <Dialog
            open={open}
            onOpenChange={(next) => {
              onOpenChange(next);
              setOpen(next);
            }}
          >
            <DialogContent closeLabel="Dismiss">
              <DialogTitle>Controlled</DialogTitle>
              <DialogDescription>Opened from outside.</DialogDescription>
            </DialogContent>
          </Dialog>
        </>
      );
    }

    render(<Controlled />);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Open" }));
    expect(
      screen.getByRole("dialog", { name: "Controlled" }),
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});

describe("Bottom sheet swipe", () => {
  function sheet(onDismiss: () => void, open = true, busy = false) {
    return (
      <Dialog open={open} onOpenChange={onDismiss}>
        <BottomSheetContent aria-busy={busy}>
          <DialogTitle>Recipients</DialogTitle>
          <DialogDescription>Choose friends.</DialogDescription>
        </BottomSheetContent>
      </Dialog>
    );
  }

  const at = (clientY: number) => ({
    pointerId: 1,
    isPrimary: true,
    button: 0,
    clientY,
  });

  function pull(distance: number) {
    const handle = screen.getByRole("dialog").firstElementChild;
    if (!handle) throw new Error("no sheet handle");
    fireEvent.pointerDown(handle, at(0));
    fireEvent.pointerMove(handle, at(distance));
    return handle;
  }

  it("returns on a short or canceled pull and accepts the next swipe at 56px", () => {
    const dismiss = vi.fn();
    render(sheet(dismiss));
    const panel = screen.getByRole("dialog");
    // Too short to count as a flick, however fast.
    fireEvent.pointerUp(pull(15), at(15));
    expect(panel.style.translate).toBe("");
    fireEvent.pointerCancel(pull(70), at(70));
    fireEvent.lostPointerCapture(pull(70), at(70));
    expect(dismiss).not.toHaveBeenCalled();

    const handle = pull(56);
    fireEvent.pointerUp(handle, at(56));
    fireEvent.lostPointerCapture(handle, at(56));
    expect(dismiss).toHaveBeenCalledOnce();
    // A controlled sheet may decline the dismissal.
    expect(panel.style.translate).toBe("");
  });

  it("doesn’t close a busy sheet", () => {
    const dismiss = vi.fn();
    const { rerender } = render(sheet(dismiss));
    const panel = screen.getByRole("dialog");

    const handle = pull(80);
    rerender(sheet(dismiss, true, true));
    fireEvent.pointerUp(handle, at(80));

    expect(panel.style.translate).toBe("");
    expect(dismiss).not.toHaveBeenCalled();
  });
});

describe("Closing a dialog", () => {
  function phone() {
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: false,
      media: query,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    onTestFinished(() => {
      vi.unstubAllGlobals();
    });
  }

  function EditName({ dismiss }: { dismiss?: "free" | "buttons" }) {
    const [name, setName] = useState("");
    return (
      <Dialog defaultOpen>
        <DialogContent
          aria-describedby={undefined}
          dirty={name !== ""}
          {...(dismiss && { dismiss })}
        >
          <DialogHeader>
            <DialogTitle>Rename</DialogTitle>
          </DialogHeader>
          <DialogBody data-testid="body">
            <Input
              aria-label="Name"
              value={name}
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
            <p>Shown to friends.</p>
          </DialogBody>
          <DialogFooter>
            <DialogCancel />
          </DialogFooter>
        </DialogContent>
      </Dialog>
    );
  }

  const form = () => screen.queryByRole("dialog", { name: "Rename" });
  const question = () =>
    screen.queryByRole("dialog", { name: "Discard your changes?" });
  const type = (name: string) => {
    fireEvent.change(screen.getByLabelText("Name"), {
      target: { value: name },
    });
  };
  const escape = () => {
    fireEvent.keyDown(document.activeElement ?? document.body, {
      key: "Escape",
    });
  };

  /** One finger, straight down by `distance` in `ms`, from `target` on. */
  function drag(target: Element, distance: number, ms = 1000) {
    const touch = (
      kind: "touchStart" | "touchMove" | "touchEnd",
      y: number,
      at: number,
    ) => {
      const finger = { clientX: 100, clientY: y };
      const event = createEvent[kind](target, {
        touches: kind === "touchEnd" ? [] : [finger],
        changedTouches: [finger],
      });
      Object.defineProperty(event, "timeStamp", { value: 5000 + at });
      fireEvent(target, event);
    };
    touch("touchStart", 100, 0);
    touch("touchMove", 100 + distance, ms);
    touch("touchEnd", 100 + distance, ms);
  }

  it("tells a flick from a slow pull of the same length", () => {
    phone();
    render(<EditName />);
    const text = screen.getByText("Shown to friends.");
    drag(text, 45, 300);
    expect(form()).toBeInTheDocument();
    drag(text, 45, 60);
    expect(form()).toBeNull();
  });

  it("asks when a flick would drop changes", () => {
    phone();
    render(<EditName />);
    type("Mocha");
    drag(screen.getByText("Shown to friends."), 45, 60);
    expect(question()).toBeInTheDocument();
  });

  it("asks before it drops changes, and keeps them if told to", async () => {
    const user = userEvent.setup();
    render(<EditName />);
    type("Mocha");

    escape();
    expect(question()).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(question()).toBeNull();
    expect(screen.getByLabelText("Name")).toHaveValue("Mocha");

    await user.click(screen.getByRole("button", { name: "Close" }));
    await user.click(screen.getByRole("button", { name: "Discard" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("closes without a question when nothing changed, or on Cancel", async () => {
    const user = userEvent.setup();
    const { unmount } = render(<EditName />);
    type("Mocha");
    type("");
    escape();
    expect(screen.queryByRole("dialog")).toBeNull();
    unmount();

    render(<EditName />);
    type("Mocha");
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("follows a finger down from its text, but not from scrolled text", () => {
    phone();
    render(<EditName />);
    const body = screen.getByTestId("body");
    const text = screen.getByText("Shown to friends.");

    body.scrollTop = 40;
    drag(text, 200);
    expect(form()).toBeInTheDocument();

    body.scrollTop = 0;
    drag(text, -200);
    expect(form()).toBeInTheDocument();
    drag(text, 200);
    expect(form()).toBeNull();
  });

  it("asks when a swipe would drop changes", () => {
    phone();
    render(<EditName />);
    type("Mocha");
    drag(screen.getByText("Shown to friends."), 200);
    expect(question()).toBeInTheDocument();
  });

  it("closes by its buttons only, if so set", async () => {
    phone();
    const user = userEvent.setup({
      pointerEventsCheck: PointerEventsCheckLevel.Never,
    });
    render(<EditName dismiss="buttons" />);
    drag(screen.getByText("Shown to friends."), 200);
    const layer = form()?.parentElement;
    if (!layer) throw new Error("the dialog has no layer");
    await user.click(layer);
    expect(form()).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(form()).toBeNull();
  });
});

describe("Leaving dialogs", () => {
  function endExit(layer: Element) {
    const event = new Event("animationend", { bubbles: true });
    Object.defineProperty(event, "animationName", { value: "exit" });
    fireEvent(layer, event);
  }

  const layers = () =>
    Array.from(document.querySelectorAll('[data-slot="dialog-overlay"]'));
  const states = () =>
    layers().map((layer) => layer.getAttribute("data-state"));

  function Form({ onEscape }: { readonly onEscape?: () => void }) {
    return (
      <DialogContent onEscapeKeyDown={onEscape}>
        <DialogTitle>Folder</DialogTitle>
        <DialogDescription>A new one.</DialogDescription>
        <Input aria-label="Name" />
        <Dialog>
          <DialogTrigger asChild>
            <Button>More</Button>
          </DialogTrigger>
          <DialogContent>
            <DialogTitle>More</DialogTitle>
            <DialogDescription>Inside.</DialogDescription>
          </DialogContent>
        </Dialog>
      </DialogContent>
    );
  }

  function Page({ onEscape }: { readonly onEscape?: () => void }) {
    const [name, setName] = useState<string | null>(null);
    return (
      <>
        <Dialog
          open={name !== null}
          onOpenChange={(open) => {
            setName(open ? "Reports" : null);
          }}
        >
          <DialogTrigger asChild>
            <Button>{name === null ? "New folder" : "Opened"}</Button>
          </DialogTrigger>
          {name === null ? null : (
            <Form {...(onEscape === undefined ? {} : { onEscape })} />
          )}
        </Dialog>
      </>
    );
  }

  /** The app's place in the page, which a modal dialog hides. */
  function atRoot() {
    const container = document.createElement("div");
    container.id = "root";
    document.body.append(container);
    onTestFinished(() => {
      container.remove();
    });
    return container;
  }

  const opener = () =>
    screen.getByRole("button", { name: /New folder|Opened/, hidden: true });

  it("frees the page at once and keeps its content until the exit ends", async () => {
    stubExits();
    const user = userEvent.setup();
    const root = atRoot();
    render(<Page />, { container: root });
    await user.click(opener());
    expect(root).toHaveAttribute("aria-hidden", "true");
    await user.type(screen.getByLabelText("Name"), "Draft");

    await user.keyboard("{Escape}");

    const [layer] = layers();
    if (layer === undefined) throw new Error("the dialog has no exit");
    expect(layer).toHaveAttribute("inert");
    expect(layer).toHaveAttribute("data-state", "closed");
    // The caller cleared what it shows; it leaves as it was.
    expect(within(layer as HTMLElement).getByLabelText("Name")).toHaveValue(
      "Draft",
    );
    expect(root).not.toHaveAttribute("aria-hidden");
    await waitFor(() => {
      expect(opener()).toHaveFocus();
    });
    expect(document.body.style.pointerEvents).not.toBe("none");

    endExit(layer);
    expect(layers()).toHaveLength(0);
    expect(opener()).toHaveTextContent("New folder");
    expect(opener()).toHaveFocus();
  });

  it("opens afresh in the middle of its exit", async () => {
    stubExits();
    const user = userEvent.setup();
    render(<Page />);
    await user.click(opener());
    await user.type(screen.getByLabelText("Name"), "Draft");
    await user.keyboard("{Escape}");
    expect(states()).toEqual(["closed"]);

    await user.click(opener());

    expect(states()).toEqual(["open"]);
    expect(screen.getByLabelText("Name")).toHaveValue("");
    expect(screen.getByRole("dialog")).toContainElement(
      document.activeElement as HTMLElement,
    );
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(opener()).toHaveFocus();
    });
  });

  it("gives each Escape one layer, also while the upper one leaves", async () => {
    stubExits();
    const onEscape = vi.fn();
    const user = userEvent.setup();
    const root = atRoot();
    render(<Page onEscape={onEscape} />, { container: root });
    await user.click(opener());
    await user.click(screen.getByRole("button", { name: "More" }));
    expect(states()).toEqual(["open", "open"]);

    await user.keyboard("{Escape}");
    expect(states()).toEqual(["open", "closed"]);
    expect(onEscape).not.toHaveBeenCalled();
    // Still over the page: only the layer below is back.
    expect(layers()[0]?.closest('[aria-hidden="true"]')).toBeNull();
    expect(root).toHaveAttribute("aria-hidden", "true");

    await user.keyboard("{Escape}");
    expect(onEscape).toHaveBeenCalledOnce();
    expect(states()).toEqual(["closed", "closed"]);

    // Nothing is left to close.
    await user.keyboard("{Escape}");
    expect(onEscape).toHaveBeenCalledOnce();
  });

  it("closes on a press on the scrim without a press on the page", async () => {
    stubExits();
    const user = userEvent.setup({
      pointerEventsCheck: PointerEventsCheckLevel.Never,
    });
    const onPage = vi.fn();
    render(
      <>
        <Button onClick={onPage}>Under</Button>
        <Page />
      </>,
    );
    await user.click(opener());
    const [layer] = layers();
    if (layer === undefined) throw new Error("no layer");

    await user.click(layer);

    expect(states()).toEqual(["closed"]);
    expect(onPage).not.toHaveBeenCalled();
  });

  it("doesn’t tell a focused field that its dialog closed", async () => {
    stubExits();
    const onBlur = vi.fn();
    const user = userEvent.setup();
    render(
      <Dialog defaultOpen>
        <DialogContent>
          <DialogTitle>Rename</DialogTitle>
          <DialogDescription>Saves when left.</DialogDescription>
          <Input aria-label="Name" onBlur={onBlur} />
        </DialogContent>
      </Dialog>,
    );
    await user.click(screen.getByLabelText("Name"));

    await user.keyboard("{Escape}");

    expect(document.body).toHaveFocus();
    expect(onBlur).not.toHaveBeenCalled();
  });

  it("keeps a dialog its caller stopped rendering, and drops it with the exit", async () => {
    stubExits();
    const user = userEvent.setup();
    function Row() {
      const [title, setTitle] = useState<string | null>("Server");
      return (
        <DialogExit>
          {title === null ? null : (
            <Dialog
              open
              onOpenChange={() => {
                setTitle(null);
              }}
            >
              <DialogContent>
                <DialogTitle>{title}</DialogTitle>
                <DialogDescription>Its access.</DialogDescription>
              </DialogContent>
            </Dialog>
          )}
        </DialogExit>
      );
    }
    render(<Row />);

    await user.keyboard("{Escape}");

    const [layer] = layers();
    if (layer === undefined) throw new Error("the dialog has no exit");
    expect(layer).toHaveAttribute("data-state", "closed");
    expect(layer).toHaveTextContent("Server");
    endExit(layer);
    expect(layers()).toHaveLength(0);
  });

  it("leaves nothing of an instant dialog, also when the one around it leaves", () => {
    stubExits();
    render(
      <Dialog defaultOpen>
        <DialogContent>
          <DialogTitle>Settings</DialogTitle>
          <DialogDescription>Accounts.</DialogDescription>
          <Dialog defaultOpen instant>
            <DialogContent>
              <DialogTitle>Key</DialogTitle>
              <DialogDescription>A secret.</DialogDescription>
              <Input aria-label="Key" defaultValue="secret" />
            </DialogContent>
          </Dialog>
        </DialogContent>
      </Dialog>,
    );
    expect(layers()).toHaveLength(2);
    const around = screen.getByRole("dialog", {
      name: "Settings",
      hidden: true,
    });

    fireEvent.click(
      within(around).getByRole("button", { name: "Close", hidden: true }),
    );

    expect(states()).toEqual(["closed"]);
    expect(screen.queryByLabelText("Key")).toBeNull();
  });

  it("closes a sheet once, however its swipe ends", () => {
    stubExits();
    const onClose = vi.fn();
    function Sheet() {
      const [open, setOpen] = useState(true);
      const close = () => {
        onClose();
        setOpen(false);
      };
      return (
        <Dialog open={open} onOpenChange={close}>
          <BottomSheetContent>
            <DialogTitle>Recipients</DialogTitle>
            <DialogDescription>Choose friends.</DialogDescription>
          </BottomSheetContent>
        </Dialog>
      );
    }
    render(<Sheet />);
    const handle = screen.getByRole("dialog").firstElementChild;
    if (!handle) throw new Error("no sheet handle");
    const at = (clientY: number) => ({
      pointerId: 1,
      isPrimary: true,
      button: 0,
      clientY,
    });

    // Escape in the middle of a swipe, which then still ends.
    fireEvent.pointerDown(handle, at(0));
    fireEvent.pointerMove(handle, at(90));
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(states()).toEqual(["closed"]);
    fireEvent.pointerUp(handle, at(90));
    fireEvent.lostPointerCapture(handle, at(90));

    expect(onClose).toHaveBeenCalledOnce();
  });
});

const MESSAGE = "Hello there";

function Thread({
  getActions,
}: {
  getActions?: (composer: HTMLTextAreaElement | null) => readonly QuickAction[];
}) {
  const { open, menu } = useQuickActions();
  const composer = useRef<HTMLTextAreaElement>(null);
  const actions = () =>
    getActions?.(composer.current) ?? [
      { label: "Copy message", icon: CopyIcon, copy: MESSAGE },
      { label: "Quote reply", icon: QuoteIcon, onSelect: vi.fn() },
    ];
  return (
    <>
      <p
        tabIndex={0}
        aria-haspopup="menu"
        onContextMenu={(event) => {
          open(event, actions);
        }}
        onKeyDown={(event) => {
          open(event, actions);
        }}
      >
        {MESSAGE}
      </p>
      {menu}
      <Textarea ref={composer} aria-label="Message" />
    </>
  );
}

describe("useQuickActions", () => {
  it("opens only on the menu keys and closes back to the trigger on Escape and Tab", async () => {
    const user = userEvent.setup();
    const getActions = vi.fn((): readonly QuickAction[] => [
      { label: "Copy message", icon: CopyIcon, copy: MESSAGE },
      { label: "Quote reply", icon: QuoteIcon, onSelect: vi.fn() },
    ]);
    render(<Thread getActions={getActions} />);
    const bubble = screen.getByText(MESSAGE);
    bubble.focus();

    await user.keyboard("a{Enter}{F10}");
    expect(getActions).not.toHaveBeenCalled();
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();

    await user.keyboard("{Shift>}{F10}{/Shift}");
    const menu = screen.getByRole("menu", { name: "Quick actions" });
    const copy = screen.getByRole("menuitem", { name: "Copy message" });
    const quote = screen.getByRole("menuitem", { name: "Quote reply" });
    expect(copy).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(quote).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(copy).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    expect(quote).toHaveFocus();

    await user.keyboard("{Escape}");
    expect(menu).not.toBeInTheDocument();
    expect(bubble).toHaveFocus();

    await user.keyboard("{ContextMenu}");
    expect(screen.getByRole("menu")).toBeInTheDocument();
    await user.tab();
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(bubble).toHaveFocus();
  });

  it("opens at the pointer on a right click, wherever the trigger is", () => {
    vi.stubGlobal("visualViewport", undefined);
    vi.stubGlobal("innerWidth", 1000);
    vi.stubGlobal("innerHeight", 700);
    render(<Thread />);
    const bubble = screen.getByText(MESSAGE);
    vi.spyOn(bubble, "getBoundingClientRect").mockReturnValue(
      new DOMRect(20, 30, 600, 40),
    );
    const offsets = () => {
      const { style } = screen.getByRole("menu");
      return [
        style.getPropertyValue("--popup-x"),
        style.getPropertyValue("--popup-y"),
      ];
    };

    fireEvent.contextMenu(bubble, { clientX: 320, clientY: 45 });
    expect(offsets()).toEqual(["320px", "45px"]);

    // A second right click moves the menu along.
    fireEvent.pointerDown(bubble, { button: 2 });
    fireEvent.contextMenu(bubble, { clientX: 140, clientY: 60 });
    expect(offsets()).toEqual(["140px", "60px"]);
  });

  it("lets an action move focus after the menu closes", async () => {
    const user = userEvent.setup();
    render(
      <Thread
        getActions={(composer) => [
          {
            label: "Quote reply",
            icon: QuoteIcon,
            onSelect: () => {
              composer?.focus();
            },
          },
        ]}
      />,
    );

    await user.pointer({
      keys: "[MouseRight]",
      target: screen.getByText(MESSAGE),
    });
    await user.click(screen.getByRole("menuitem", { name: "Quote reply" }));

    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveFocus();
  });

  it("puts what copies selected text first, above a line", () => {
    render(<Thread />);
    const bubble = screen.getByText(MESSAGE);
    window.getSelection()?.selectAllChildren(bubble);

    expect(fireEvent.contextMenu(bubble)).toBe(false);
    expect(
      Array.from(
        screen.getByRole("menu").children,
        (item) => item.textContent || item.getAttribute("role"),
      ),
    ).toEqual(["Copy", "separator", "Copy message", "Quote reply"]);
    window.getSelection()?.removeAllRanges();
  });

  it("copies, confirms, and closes", async () => {
    const user = userEvent.setup();
    render(<Thread />);
    const bubble = screen.getByText(MESSAGE);

    await user.pointer({ keys: "[MouseRight]", target: bubble });
    await user.click(screen.getByRole("menuitem", { name: "Copy message" }));

    expect(await screen.findByText("Copied.")).toBeInTheDocument();
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    await expect(navigator.clipboard.readText()).resolves.toBe(MESSAGE);
  });

  it("reports a refused copy in the status without a dialog", async () => {
    const user = userEvent.setup();
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(
      new DOMException("Write permission denied.", "NotAllowedError"),
    );
    render(<Thread />);
    const bubble = screen.getByText(MESSAGE);
    bubble.focus();

    await user.keyboard("{ContextMenu}{Enter}");

    expect(await screen.findByText("Copy failed.")).toBeInTheDocument();
    expect(screen.queryByText("Copied.")).not.toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(bubble).toHaveFocus();
  });

  it("copies with the older command where the page has no clipboard, as on plain HTTP", async () => {
    const user = userEvent.setup();
    vi.spyOn(navigator, "clipboard", "get").mockReturnValue(
      undefined as unknown as Clipboard,
    );
    const copied: string[] = [];
    Object.defineProperty(document, "execCommand", {
      configurable: true,
      value: () => copied.push(document.getSelection()?.toString() ?? "") > 0,
    });
    onTestFinished(() => {
      Reflect.deleteProperty(document, "execCommand");
    });
    render(<Thread />);

    await user.pointer({
      keys: "[MouseRight]",
      target: screen.getByText(MESSAGE),
    });

    await user.click(screen.getByRole("menuitem", { name: "Copy message" }));
    expect(copied).toEqual([MESSAGE]);
    expect(await screen.findByText("Copied.")).toBeInTheDocument();
  });
});
