import { fireEvent, render, screen } from "@testing-library/react";
import userEvent, {
  PointerEventsCheckLevel,
} from "@testing-library/user-event";
import { CopyIcon, QuoteIcon } from "lucide-react";
import { useRef, useState } from "react";
import { describe, expect, it, vi } from "vitest";

import {
  Badge,
  BottomSheetContent,
  Button,
  Checkbox,
  cn,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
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
          <DialogTitle>About croffle</DialogTitle>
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

    const dialog = screen.getByRole("dialog", { name: "About croffle" });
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
      <Dialog open={open}>
        <BottomSheetContent onDismiss={onDismiss} aria-busy={busy}>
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
    fireEvent.pointerUp(pull(55), at(55));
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

  it("never closes a busy or reopened sheet on a previous swipe's completion", () => {
    const dismiss = vi.fn();
    const { rerender } = render(sheet(dismiss));
    const panel = screen.getByRole("dialog");
    // jsdom has no CSS transitions. Drive the end of this one explicitly.
    const slide = {
      transitionProperty: "translate",
      onfinish: null as (() => void) | null,
    };
    Object.defineProperty(panel, "getAnimations", { value: () => [slide] });

    fireEvent.pointerUp(pull(80), at(80));
    rerender(sheet(dismiss, true, true));
    slide.onfinish?.();
    expect(panel.style.translate).toBe("");
    expect(dismiss).not.toHaveBeenCalled();

    rerender(sheet(dismiss));
    fireEvent.pointerUp(pull(80), at(80));
    rerender(sheet(dismiss, false));
    rerender(sheet(dismiss));
    slide.onfinish?.();
    expect(dismiss).not.toHaveBeenCalled();
    fireEvent.pointerUp(pull(80), at(80));
    expect(dismiss).toHaveBeenCalledOnce();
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

  it("keeps the browser menu over selected text", () => {
    render(<Thread />);
    const bubble = screen.getByText(MESSAGE);
    window.getSelection()?.selectAllChildren(bubble);

    expect(fireEvent.contextMenu(bubble)).toBe(true);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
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

  it("hides copy actions where the page has no clipboard, as on plain HTTP", async () => {
    const user = userEvent.setup();
    vi.spyOn(navigator, "clipboard", "get").mockReturnValue(
      undefined as unknown as Clipboard,
    );
    render(<Thread />);

    await user.pointer({
      keys: "[MouseRight]",
      target: screen.getByText(MESSAGE),
    });

    expect(
      screen.getByRole("menuitem", { name: "Quote reply" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("menuitem", { name: "Copy message" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
