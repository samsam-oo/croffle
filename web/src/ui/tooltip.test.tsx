import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { Button, Tooltip } from "./index";

function renderTool() {
  render(
    <Tooltip label="Bold" shortcut="Ctrl+B">
      {(trigger) => (
        <Button size="icon" {...trigger}>
          B
        </Button>
      )}
    </Tooltip>,
  );
  return screen.getByRole("button", { name: "Bold" });
}

describe("Tooltip", () => {
  it("names its trigger and describes the shortcut while hidden", () => {
    const button = renderTool();
    expect(button).toHaveAccessibleDescription("Ctrl+B");
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("opens on focus and Escape closes it until the next focus", async () => {
    const user = userEvent.setup();
    const button = renderTool();
    await user.tab();
    expect(button).toHaveFocus();
    expect(screen.getByRole("tooltip")).toHaveTextContent("BoldCtrl+B");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("tooltip")).toBeNull();
    expect(button).toHaveFocus();
    await user.tab();
    await user.tab({ shift: true });
    expect(screen.getByRole("tooltip")).toBeVisible();
  });

  it("dismisses on click until the pointer returns", async () => {
    const user = userEvent.setup();
    const button = renderTool();
    await user.hover(button);
    expect(screen.getByRole("tooltip")).toBeVisible();
    await user.click(button);
    expect(screen.queryByRole("tooltip")).toBeNull();
    await user.unhover(button);
    await user.hover(button);
    expect(screen.getByRole("tooltip")).toBeVisible();
  });

  it("dismisses on keyboard activation even if focus stays on the trigger", async () => {
    const user = userEvent.setup();
    const button = renderTool();
    await user.tab();
    expect(screen.getByRole("tooltip")).toBeVisible();
    await user.keyboard("{Enter}");
    expect(button).toHaveFocus();
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("stays open while the pointer moves onto it", async () => {
    const user = userEvent.setup();
    const button = renderTool();
    await user.hover(button);
    const tooltip = screen.getByRole("tooltip");
    await user.hover(tooltip);
    expect(screen.getByRole("tooltip")).toBeVisible();
    await user.unhover(tooltip);
    expect(screen.queryByRole("tooltip")).toBeNull();
  });
});
