import { render, screen } from "@testing-library/react";
import userEvent, {
  PointerEventsCheckLevel,
} from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import {
  Badge,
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
