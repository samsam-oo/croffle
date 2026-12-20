import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Button } from "../../ui";
import { useFloatingList } from "./floatingList";

/** jsdom lays nothing out: each choice is this many px high. */
const ROW = 32;

/**
 * A button whose `count` choices float as a list preferring the space over
 * it, choice `pressed` being the current one, with another button after it.
 */
function Harness({
  count = 3,
  pressed = 0,
}: {
  readonly count?: number;
  readonly pressed?: number;
}) {
  const [open, setOpen] = useState(false);
  const { root, trigger, list, attributes, close, onKeyDown, onBlur } =
    useFloatingList<HTMLDivElement>(open, setOpen, "above");
  return (
    <>
      <div ref={root} onKeyDown={onKeyDown} onBlur={onBlur}>
        <Button
          ref={trigger}
          aria-expanded={open}
          onClick={() => {
            if (open) close();
            else setOpen(true);
          }}
        >
          Level
        </Button>
        {open ? (
          <div ref={list} role="group" aria-label="Levels" {...attributes}>
            {Array.from({ length: count }, (_, index) => (
              <Button
                key={index}
                data-index={index}
                aria-pressed={index === pressed}
                onClick={close}
              >
                {`Level ${String(index)}`}
              </Button>
            ))}
          </div>
        ) : null}
      </div>
      <Button>After</Button>
    </>
  );
}

function opener() {
  return screen.getByRole("button", { name: "Level" });
}

function queryList() {
  return screen.queryByRole("group", { name: "Levels" });
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("useFloatingList", () => {
  it("keeps the focus on its button while open and returns it there only when the list is closed on purpose", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.click(opener());
    expect(queryList()).toBeInTheDocument();
    expect(opener()).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(queryList()).not.toBeInTheDocument();
    expect(opener()).toHaveFocus();

    // A choice closes the list and gives the focus back to the button.
    await user.click(opener());
    await user.click(screen.getByRole("button", { name: "Level 2" }));
    expect(queryList()).not.toBeInTheDocument();
    expect(opener()).toHaveFocus();

    // A press outside closes it where the press went.
    await user.click(opener());
    await user.click(document.body);
    expect(queryList()).not.toBeInTheDocument();
    expect(opener()).not.toHaveFocus();

    // So does the focus leaving it with Tab, past the last choice.
    await user.click(opener());
    await user.keyboard("{End}");
    expect(screen.getByRole("button", { name: "Level 2" })).toHaveFocus();
    await user.tab();
    expect(queryList()).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "After" })).toHaveFocus();
  });

  it("floats over its button while all of it fits there, else under it", async () => {
    // Every box is ROW px high and `top` px down the 768px window; the list
    // needs 200px.
    let top = 600;
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      () => ({
        x: 0,
        y: top,
        left: 0,
        top,
        right: 120,
        bottom: top + ROW,
        width: 120,
        height: ROW,
        toJSON: () => ({}),
      }),
    );
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(200);
    const user = userEvent.setup();
    render(<Harness />);

    await user.click(opener());
    expect(queryList()).toHaveAttribute("data-side", "above");
    await user.keyboard("{Escape}");

    // Too close to the top for all of it: under the button, where it fits.
    top = 40;
    await user.click(opener());
    expect(queryList()).not.toHaveAttribute("data-side");
    expect(queryList()).not.toHaveAttribute("data-room");
  });

  it("opens a long list scrolled to show its pressed choice", async () => {
    // The list shows four rows of twelve; choice 9 is pressed.
    const view = 4 * ROW;
    vi.spyOn(HTMLElement.prototype, "offsetTop", "get").mockImplementation(
      function (this: HTMLElement) {
        return Number(this.dataset["index"] ?? 0) * ROW;
      },
    );
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(ROW);
    vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(
      function (this: Element) {
        return this.getAttribute("role") === "group" ? view : 0;
      },
    );
    const scrolled: number[] = [];
    vi.spyOn(Element.prototype, "scrollTop", "set").mockImplementation(
      (value: number) => {
        scrolled.push(value);
      },
    );
    const user = userEvent.setup();
    render(<Harness count={12} pressed={9} />);

    await user.click(opener());
    expect(scrolled).toHaveLength(1);
    const scrollTop = scrolled[0] ?? Number.NaN;
    const pressedTop = 9 * ROW;
    expect(scrollTop).toBeLessThanOrEqual(pressedTop);
    expect(pressedTop + ROW).toBeLessThanOrEqual(scrollTop + view);
  });
});
