import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it } from "vitest";

import { trackTouchFocus } from "./touchFocus";
import { Button, Input, Textarea } from "./ui";

const root = document.documentElement;

beforeEach(trackTouchFocus);

it("keeps a tapped field in touch mode through typing, composition and Return, until Tab", async () => {
  const user = userEvent.setup();
  render(
    <>
      <Textarea />
      <Button>Send</Button>
    </>,
  );
  const field = screen.getByRole("textbox");
  field.focus();
  expect(root).not.toHaveAttribute("data-touch-focus");
  fireEvent.pointerDown(field, { pointerType: "touch" });
  await user.keyboard("a ");
  fireEvent.keyDown(field, { key: "ArrowDown", isComposing: true });
  fireEvent.keyDown(field, { key: "Escape", keyCode: 229 });
  await user.keyboard("{Enter}");
  expect(field).toHaveValue("a \n");
  expect(field).toHaveFocus();
  expect(root).toHaveAttribute("data-touch-focus");

  await user.tab();
  expect(screen.getByRole("button")).toHaveFocus();
  expect(root).not.toHaveAttribute("data-touch-focus");
});

it("restores keyboard focus styling before a shortcut or control handles its key", () => {
  render(
    <>
      <Input type="search" />
      <Button
        onKeyDown={(event) => {
          event.stopPropagation();
        }}
      >
        Open
      </Button>
    </>,
  );
  const field = screen.getByRole("searchbox");
  fireEvent.pointerDown(field, { pointerType: "touch" });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(root).toHaveAttribute("data-touch-focus");
  fireEvent.keyDown(field, { key: "k", metaKey: true });
  expect(root).not.toHaveAttribute("data-touch-focus");

  const button = screen.getByRole("button");
  for (const key of ["ArrowDown", "Enter", " "]) {
    fireEvent.pointerDown(button, { pointerType: "touch" });
    expect(root).toHaveAttribute("data-touch-focus");
    fireEvent.keyDown(button, { key });
    expect(root).not.toHaveAttribute("data-touch-focus");
  }
});

it("resets for a mouse or leaving the window, not for focus moving within it", () => {
  render(<Input />);
  const field = screen.getByRole("textbox");
  fireEvent.pointerDown(field, { pointerType: "pen" });
  field.focus();
  field.blur();
  expect(root).toHaveAttribute("data-touch-focus");
  fireEvent.pointerDown(field, { pointerType: "mouse" });
  expect(root).not.toHaveAttribute("data-touch-focus");

  fireEvent.pointerDown(field, { pointerType: "touch" });
  window.dispatchEvent(new Event("blur"));
  expect(root).not.toHaveAttribute("data-touch-focus");
});
