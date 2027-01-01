import {
  act,
  createEvent,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import { QuoteIcon } from "lucide-react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { haptic } from "../ios";
import { Button, useQuickActions, type QuickAction } from "./index";

vi.mock(import("../ios"), async (importOriginal) => ({
  ...(await importOriginal()),
  haptic: vi.fn(),
}));

const onSelect = vi.fn();
const QUOTE: QuickAction = { label: "Quote reply", icon: QuoteIcon, onSelect };

function Harness({
  actions = [QUOTE],
}: {
  readonly actions?: readonly QuickAction[];
}) {
  const { open, menu } = useQuickActions();
  return (
    <>
      <p
        onTouchStart={(event) => {
          open(event, () => actions);
        }}
        onContextMenu={(event) => {
          open(event, () => actions);
        }}
      >
        Hello
      </p>
      <Button
        onTouchStart={(event) => {
          open(event, () => actions);
        }}
        onClick={(event) => {
          open(event, () => actions);
        }}
      >
        More
      </Button>
      {menu}
    </>
  );
}

const more = () => screen.getByRole("button", { name: "More" });
const message = () => screen.getByText("Hello");

/** Fires a touch event with fingers at these heights; false if prevented. */
function touch(
  kind: "touchStart" | "touchMove" | "touchEnd" | "touchCancel",
  target: HTMLElement,
  ...fingers: readonly number[]
): boolean {
  const event = createEvent[kind](target);
  Object.defineProperty(event, "touches", {
    value: fingers.map((clientY) => ({ clientX: 5, clientY })),
  });
  return fireEvent(target, event);
}

function wait(ms: number) {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.mocked(haptic).mockClear();
  onSelect.mockClear();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("a menu button", () => {
  it("opens on a tap with one tick, and none as an action closes it", () => {
    render(<Harness />);
    touch("touchStart", more(), 5);
    wait(100);
    // Not prevented, so the browser goes on to click.
    expect(touch("touchEnd", more())).toBe(true);
    expect(haptic).not.toHaveBeenCalled();
    fireEvent.click(more());
    wait(1000);
    expect(haptic).toHaveBeenCalledExactlyOnceWith("selection");

    fireEvent.click(screen.getByRole("menuitem", { name: "Quote reply" }));
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(haptic).toHaveBeenCalledOnce();
  });

  /** One press, as browsers report it: the pointer first, the click last. */
  function press(pointerType: "touch" | "mouse") {
    const target = more();
    fireEvent.pointerDown(target, { pointerType });
    if (pointerType === "touch") {
      touch("touchStart", target, 5);
      touch("touchEnd", target);
    }
    fireEvent.click(target, { detail: 1 });
  }

  it.each(["touch", "mouse"] as const)(
    "closes on a second %s press instead of opening again",
    (pointerType) => {
      render(<Harness />);
      for (let round = 0; round < 2; round += 1) {
        press(pointerType);
        expect(screen.getByRole("menu")).toBeInTheDocument();
        press(pointerType);
        expect(screen.queryByRole("menu")).not.toBeInTheDocument();
      }
    },
  );

  it("opens again after a press that closed it and was let go elsewhere", () => {
    render(<Harness />);
    press("mouse");
    // Dragged off the button, so no click follows.
    fireEvent.pointerDown(more(), { pointerType: "mouse" });
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    press("mouse");
    expect(screen.getByRole("menu")).toBeInTheDocument();
    // The keyboard has no press of its own.
    fireEvent.pointerDown(more(), { pointerType: "mouse" });
    fireEvent.click(more(), { detail: 1 });
    fireEvent.click(more(), { detail: 0 });
    expect(screen.getByRole("menu")).toBeInTheDocument();
  });

  it("opens under itself before a resting finger lifts, and stays open", () => {
    vi.stubGlobal("visualViewport", undefined);
    vi.stubGlobal("innerWidth", 1000);
    vi.stubGlobal("innerHeight", 700);
    render(<Harness />);
    vi.spyOn(more(), "getBoundingClientRect").mockReturnValue(
      new DOMRect(20, 30, 40, 40),
    );
    touch("touchStart", more(), 35);
    wait(399);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    wait(1);
    const menu = screen.getByRole("menu");
    expect(menu.style.getPropertyValue("--popup-x")).toBe("20px");

    // Prevented, so the release clicks neither the button nor an action.
    expect(touch("touchMove", more(), 60)).toBe(false);
    expect(touch("touchEnd", more())).toBe(false);
    wait(1000);
    expect(menu).toBeInTheDocument();
    expect(onSelect).not.toHaveBeenCalled();
    expect(haptic).toHaveBeenCalledExactlyOnceWith("selection");
  });

  it.each([
    {
      name: "a moving finger",
      disturb: () => touch("touchMove", more(), 20),
    },
    {
      name: "a second finger",
      disturb: () => touch("touchStart", message(), 5, 50),
    },
    {
      name: "a canceled touch",
      disturb: () => touch("touchCancel", more()),
    },
    {
      name: "a scrolling list",
      disturb: () => fireEvent.scroll(document),
    },
  ])("does not take $name for a long press", ({ disturb }) => {
    render(<Harness />);
    touch("touchStart", more(), 5);
    wait(100);
    disturb();
    wait(1000);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(haptic).not.toHaveBeenCalled();
  });

  it("stays still with nothing to offer", () => {
    render(<Harness actions={[]} />);
    fireEvent.click(more());
    touch("touchStart", more(), 5);
    wait(1000);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(haptic).not.toHaveBeenCalled();
  });
});

describe("a message", () => {
  it("is lifted by a long press as a copy that repeats no id", () => {
    function Message() {
      const { open, menu } = useQuickActions();
      return (
        <>
          <p
            onTouchStart={(event) => {
              open(event, () => [QUOTE], { lift: "end" });
            }}
          >
            Hello <b id="part">you</b>
          </p>
          {menu}
        </>
      );
    }
    render(<Message />);
    const bubble = screen.getByText("Hello");
    touch("touchStart", bubble, 5);
    wait(400);
    touch("touchEnd", bubble);
    expect(document.querySelectorAll("#part")).toHaveLength(1);
    const stage = document.querySelector<HTMLElement>(
      '[data-slot="menu-lift"]',
    );
    expect(stage).toHaveTextContent("Hello you");
    expect(bubble).toHaveAttribute("data-lifted");

    // A reply being written scrolls the log under it.
    fireEvent.scroll(document);
    fireEvent.pointerDown(stage ?? document);
    expect(screen.getByRole("menu")).toBeInTheDocument();
    fireEvent.click(stage ?? document);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(stage).not.toBeInTheDocument();
    expect(bubble).not.toHaveAttribute("data-lifted");
  });

  it.each([
    { name: "stays as a keyboard opens", coarse: true, width: 390, open: true },
    { name: "closes on a turn", coarse: true, width: 844, open: false },
    {
      name: "closes as a window is resized",
      coarse: false,
      width: 390,
      open: false,
    },
  ])("has a menu that $name", ({ coarse, width, open }) => {
    vi.stubGlobal("innerWidth", 390);
    vi.stubGlobal("matchMedia", () => ({ matches: coarse }));
    render(<Harness />);
    fireEvent.contextMenu(message());
    vi.stubGlobal("innerWidth", width);
    vi.stubGlobal("innerHeight", 390);
    fireEvent(window, new Event("resize"));
    // The log goes to its end after the keyboard.
    fireEvent.scroll(document);
    expect(screen.queryAllByRole("menu")).toHaveLength(open ? 1 : 0);
  });

  it("ticks once for a long press the browser reports as well", () => {
    render(<Harness />);
    touch("touchStart", message(), 5);
    wait(400);
    fireEvent.contextMenu(message());
    touch("touchEnd", message());
    expect(screen.getByRole("menu")).toBeInTheDocument();
    expect(haptic).toHaveBeenCalledExactlyOnceWith("selection");
  });

  it("opens without a tick on a right click", () => {
    render(<Harness />);
    fireEvent.contextMenu(message());
    expect(screen.getByRole("menu")).toBeInTheDocument();
    expect(haptic).not.toHaveBeenCalled();
  });
});
