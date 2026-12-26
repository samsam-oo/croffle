import {
  act,
  createEvent,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import { Archive } from "lucide-react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { haptic } from "../../ios";
import { useQuickActions } from "../../ui";
import { TreeRow } from "./TreeRow";

vi.mock(import("../../ios"), async (importOriginal) => ({
  ...(await importOriginal()),
  haptic: vi.fn(),
}));

const onDragTouch = vi.fn();
const onActivate = vi.fn();
const onArchive = vi.fn();

function Harness() {
  const { open, menu } = useQuickActions();
  return (
    <ul>
      <TreeRow
        rowKey="c:41"
        title="Trip"
        icon={null}
        drag={{
          onDragEnter: vi.fn(),
          onDragOver: vi.fn(),
          onDragLeave: vi.fn(),
          onDrop: vi.fn(),
          onKeyDown: vi.fn(),
          onTouchStart: onDragTouch,
          "data-drop-key": "c:41",
        }}
        actions={() => [
          { label: "Archive chat", icon: Archive, onSelect: onArchive },
        ]}
        onActivate={onActivate}
        onQuick={open}
      />
      {menu}
    </ul>
  );
}

/** Rests a finger on `target` past a long press; false if no click follows. */
function hold(target: HTMLElement): boolean {
  const start = createEvent.touchStart(target);
  Object.defineProperty(start, "touches", {
    value: [{ clientX: 5, clientY: 5 }],
  });
  fireEvent(target, start);
  act(() => {
    vi.advanceTimersByTime(400);
  });
  return fireEvent.touchEnd(target);
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  render(<Harness />);
});

afterEach(() => {
  vi.useRealTimers();
});

it("opens the actions on a long press of their button, without a drag", () => {
  expect(hold(screen.getByRole("button", { name: "Actions for Trip" }))).toBe(
    false,
  );
  expect(
    screen.getByRole("menuitem", { name: "Archive chat" }),
  ).toBeInTheDocument();
  expect(haptic).toHaveBeenCalledExactlyOnceWith("selection");
  expect(onDragTouch).not.toHaveBeenCalled();
  expect(onActivate).not.toHaveBeenCalled();
  expect(onArchive).not.toHaveBeenCalled();
});

it("leaves a long press of the row itself to the drag", () => {
  hold(screen.getByRole("button", { name: "Trip" }));
  expect(onDragTouch).toHaveBeenCalledOnce();
  expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  expect(haptic).not.toHaveBeenCalled();
});
