import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import App from "./App";

afterEach(() => {
  document.documentElement.classList.remove("dark");
});

describe("App", () => {
  it("shows the selected bot in the conversation and the screen panel", async () => {
    const user = userEvent.setup();
    render(<App />);

    const roster = screen.getByRole("navigation", { name: "Bots" });
    expect(
      within(roster).getByRole("button", { name: /Scout/ }),
    ).toHaveAttribute("aria-current", "true");
    expect(
      screen.getByRole("heading", { level: 2, name: "Scout" }),
    ).toBeInTheDocument();

    await user.click(within(roster).getByRole("button", { name: /Fern/ }));

    expect(
      within(roster).getByRole("button", { name: /Fern/ }),
    ).toHaveAttribute("aria-current", "true");
    expect(
      within(roster).getByRole("button", { name: /Scout/ }),
    ).not.toHaveAttribute("aria-current");
    expect(
      screen.getByRole("heading", { level: 2, name: "Fern" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("list", { name: "Conversation with Fern" }),
    ).toHaveTextContent("one-time code");
    const panel = screen.getByRole("complementary", { name: "Screen" });
    expect(panel).toHaveTextContent("Fern");
    expect(panel).toHaveTextContent("Blocked");
  });

  it("shows an empty state for a bot without messages", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: /Moss/ }));

    expect(
      screen.getByText("No conversation with Moss yet"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("list", { name: /Conversation with/ }),
    ).not.toBeInTheDocument();
  });

  it("keeps chat and takeover disabled in the static preview", () => {
    render(<App />);

    expect(
      screen.getByRole("textbox", { name: "Message Scout" }),
    ).toBeDisabled();
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Take over" })).toBeDisabled();
  });

  it("starts light and toggles to dark and back to light", async () => {
    const user = userEvent.setup();
    render(<App />);
    const root = document.documentElement;

    expect(root).not.toHaveClass("dark");
    await user.click(
      screen.getByRole("button", { name: "Switch to dark theme" }),
    );
    expect(root).toHaveClass("dark");

    await user.click(
      screen.getByRole("button", { name: "Switch to light theme" }),
    );
    expect(root).not.toHaveClass("dark");
    expect(
      screen.getByRole("button", { name: "Switch to dark theme" }),
    ).toBeInTheDocument();
  });

  it("opens and closes the about dialog with the keyboard", async () => {
    const user = userEvent.setup();
    render(<App />);
    const trigger = screen.getByRole("button", { name: "About this preview" });

    trigger.focus();
    await user.keyboard("{Enter}");

    const dialog = screen.getByRole("dialog", { name: "About this preview" });
    expect(dialog).toHaveAccessibleDescription(/static interface foundation/);
    expect(dialog.contains(document.activeElement)).toBe(true);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();

    await user.keyboard(" ");
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: "Done" }),
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
  });
});
