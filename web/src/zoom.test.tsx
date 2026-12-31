import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { fireEvent, render, screen } from "@testing-library/react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";

import {
  Button,
  changeShortcuts,
  Dialog,
  DialogContent,
  DialogTitle,
  resetShortcuts,
  useWorkspaceShortcut,
} from "./ui";
import { zoomByKeys } from "./zoom";

const MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0)";
const root = document.documentElement;

/** Every command that the page gave the app. */
let calls: unknown[] = [];

/** Whether something is left for whatever is around the page to do. */
function press(init: KeyboardEventInit, on: Element = document.body): boolean {
  const free = fireEvent.keyDown(on, init);
  vi.runAllTimers();
  return free;
}

const minus = { key: "-", code: "Minus", ctrlKey: true };

beforeAll(zoomByKeys);

beforeEach(() => {
  vi.useFakeTimers();
  calls = [];
  mockIPC((command, args) => {
    calls.push([command, args]);
  });
  root.dataset["croffleZoom"] = "true";
});

afterEach(() => {
  delete root.dataset["croffleZoom"];
  resetShortcuts();
  clearMocks();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("in an app that zooms the page", () => {
  it.each<[string, KeyboardEventInit, number]>([
    ["plus", { key: "+", code: "Equal", shiftKey: true }, 1],
    ["unshifted plus", { key: "=", code: "Equal" }, 1],
    ["a German plus", { key: "+", code: "BracketRight" }, 1],
    ["minus", { key: "-", code: "Minus" }, -1],
    ["zero", { key: "0", code: "Digit0" }, 0],
    ["a French zero", { key: "à", code: "Digit0" }, 0],
    ["plus on the number pad", { key: "+", code: "NumpadAdd" }, 1],
    ["minus on the number pad", { key: "-", code: "NumpadSubtract" }, -1],
    ["zero on the number pad", { key: "0", code: "Numpad0" }, 0],
  ])("asks it for one step on %s", (_name, init, step) => {
    expect(press({ ...init, ctrlKey: true })).toBe(false);
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(MAC);
    expect(press({ ...init, metaKey: true })).toBe(false);
    expect(calls).toEqual([
      ["zoom_page", { step }],
      ["zoom_page", { step }],
    ]);
  });

  it("leaves the other system's key, AltGr and typing alone", () => {
    const key = { key: "-", code: "Minus" };
    expect(press(key)).toBe(true);
    expect(press({ ...key, metaKey: true })).toBe(true);
    expect(press({ ...key, ctrlKey: true, altKey: true })).toBe(true);
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(MAC);
    expect(press({ ...key, ctrlKey: true })).toBe(true);
    expect(press({ ...key, ctrlKey: true, metaKey: true })).toBe(true);
    expect(calls).toEqual([]);
  });

  it("leaves a key to what took it, also if that stops the key", () => {
    render(
      <>
        <Button
          onKeyDown={(event) => {
            event.preventDefault();
          }}
        >
          View
        </Button>
        <Button
          onKeyDown={(event) => {
            event.preventDefault();
            event.stopPropagation();
          }}
        >
          Screen
        </Button>
      </>,
    );
    press(minus, screen.getByText("View"));
    press(minus, screen.getByText("Screen"));
    expect(calls).toEqual([]);
  });

  it("also zooms from a dialog that keeps keys from the page below", () => {
    render(
      <Dialog open>
        <DialogContent
          aria-describedby={undefined}
          closeLabel="Close"
          onKeyDown={(event) => {
            event.stopPropagation();
          }}
        >
          <DialogTitle>Add</DialogTitle>
        </DialogContent>
      </Dialog>,
    );
    press(minus, screen.getByRole("button", { name: "Close" }));
    expect(calls).toEqual([["zoom_page", { step: -1 }]]);
  });

  it("lets a shortcut that the user gave the keys act instead", () => {
    const stop = vi.fn();
    function Workspace() {
      useWorkspaceShortcut("stop", stop);
      return null;
    }
    changeShortcuts({ stop: [{ key: "-", code: "Minus", mod: true }] });
    const { unmount } = render(<Workspace />);
    press(minus);
    expect(stop).toHaveBeenCalledOnce();
    expect(calls).toEqual([]);
    // With nothing to do for it, the key zooms again.
    unmount();
    press(minus);
    expect(calls).toEqual([["zoom_page", { step: -1 }]]);
  });

  it("works on when the app refuses a step", async () => {
    vi.useRealTimers();
    mockIPC((command) => {
      calls.push(command);
      throw new Error("forbidden");
    });
    fireEvent.keyDown(document.body, minus);
    fireEvent.keyDown(document.body, minus);
    await vi.waitFor(() => {
      expect(calls).toEqual(["zoom_page", "zoom_page"]);
    });
  });
});

it("does nothing in a browser, on a phone, or in an app from before it", () => {
  delete root.dataset["croffleZoom"];
  expect(press(minus)).toBe(true);
  expect(calls).toEqual([]);
});
