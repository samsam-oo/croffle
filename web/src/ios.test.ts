import { invoke } from "@tauri-apps/api/core";
import { createEvent, fireEvent } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { nativeNotifications } from "./nativeNotifications";
import { closeKeyboardByTouch, haptic } from "./ios";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

type Point = readonly [x: number, y: number];

/** Resolves once the first request to the app was refused. */
async function refusal() {
  await expect(vi.mocked(invoke).mock.results[0]?.value).rejects.toThrow(
    "refused",
  );
}

let stop: (() => void) | null = null;

beforeEach(() => {
  vi.mocked(invoke).mockReset().mockResolvedValue(undefined);
  document.documentElement.dataset["croffleIos"] = "true";
});

afterEach(() => {
  stop?.();
  stop = null;
  document.documentElement.removeAttribute("data-croffle-ios");
  document.documentElement.classList.remove("dark");
  document.body.replaceChildren();
  localStorage.clear();
});

function add<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  parent: Element = document.body,
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  parent.append(element);
  return element;
}

/** Fires a touch event at `at` ms with the fingers left on the screen. */
function touch(
  kind: "touchStart" | "touchMove" | "touchEnd" | "touchCancel",
  target: Element,
  fingers: readonly Point[],
  at = 0,
) {
  const event = createEvent[kind](target);
  Object.defineProperty(event, "touches", {
    value: fingers.map(([clientX, clientY]) => ({ clientX, clientY })),
  });
  Object.defineProperty(event, "timeStamp", { value: at });
  return fireEvent(target, event);
}

function tap(target: Element, held = 80) {
  touch("touchStart", target, [[100, 100]]);
  touch("touchEnd", target, [], held);
}

/** Moves one finger along `path`, 20 ms apart, and lifts it. */
function swipe(target: Element, ...path: readonly Point[]) {
  path.forEach((point, index) => {
    touch(
      index === 0 ? "touchStart" : "touchMove",
      target,
      [point],
      index * 20,
    );
  });
  touch("touchEnd", target, [], path.length * 20);
}

function swipeDown(target: Element) {
  swipe(target, [100, 100], [102, 120], [104, 150]);
}

function swipeUp(target: Element) {
  swipe(target, [100, 150], [102, 130], [104, 100]);
}

/** A focused message field with a draft, its caret at the end. */
function focusedDraft() {
  const field = add("textarea");
  field.value = "A draft";
  field.focus();
  field.setSelectionRange(7, 7);
  return field;
}

describe("haptic", () => {
  // An app from before `lift` refuses it.
  it.each(["selection", "lift"] as const)(
    "asks the iOS app for a %s, and outlives its refusal",
    async (kind) => {
      vi.mocked(invoke).mockRejectedValue(new Error("refused"));
      haptic(kind);
      expect(invoke).toHaveBeenCalledExactlyOnceWith("ios_haptic", { kind });
      // Left unhandled, the refusal would fail the run.
      await refusal();
    },
  );

  it("asks nothing of a browser or another app", () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    haptic("impact");
    expect(invoke).not.toHaveBeenCalled();
  });
});

describe("nativeNotifications", () => {
  const GATEWAY = "https://gateway.example.com";
  const SHORTEST = `s1.${"aZ9-".repeat(16)}`;
  const LONGEST = `s1.${"aZ9_".repeat(1536)}`;

  it.each([
    { name: "the shortest token", token: SHORTEST },
    { name: "the longest token", token: LONGEST },
    { name: "that they are off", token: null },
  ])("answers $name", async ({ token }) => {
    vi.mocked(invoke).mockResolvedValue({ send_token: token });
    await expect(nativeNotifications("sync", GATEWAY)).resolves.toEqual({
      token,
    });
    expect(invoke).toHaveBeenCalledExactlyOnceWith("ios_notifications", {
      action: "sync",
      gateway: GATEWAY,
    });
  });

  it.each([
    { name: "nothing", answer: undefined },
    { name: "no token", answer: {} },
    { name: "a number", answer: { send_token: 7 } },
    { name: "an earlier format", answer: { send_token: "ab".repeat(32) } },
    { name: "too short", answer: { send_token: SHORTEST.slice(0, -1) } },
    { name: "too long", answer: { send_token: `${LONGEST}a` } },
    { name: "padding", answer: { send_token: `${SHORTEST}=` } },
    { name: "a line break", answer: { send_token: `${SHORTEST}\n` } },
    {
      name: "a revoke token",
      answer: { send_token: SHORTEST.replace("s1.", "r1.") },
    },
  ])("takes no other answer: $name", async ({ answer }) => {
    vi.mocked(invoke).mockResolvedValue(answer);
    await expect(nativeNotifications("enable", GATEWAY)).resolves.toEqual({
      fault: "unsupported",
    });
  });

  it.each([
    ["denied", "denied"],
    ["mismatch", "mismatch"],
    ["unavailable", "unavailable"],
    ["Command ios_notifications not found", "unsupported"],
  ])("tells the refusal %s as %s", async (refusal, fault) => {
    vi.mocked(invoke).mockRejectedValue(refusal);
    await expect(nativeNotifications("enable", GATEWAY)).resolves.toEqual({
      fault,
    });
  });
});

describe("the theme of the iOS app", () => {
  /** Imported anew, as by a page that just loaded: nothing was sent yet. */
  async function load() {
    vi.resetModules();
    const { restoreTheme } = await import("./features/theme/theme");
    return (theme: "light" | "dark" | "system") => {
      localStorage.setItem("croffle.theme", theme);
      restoreTheme();
    };
  }

  it("follows the page's, told once per change", async () => {
    const show = await load();
    show("light");
    show("light");
    show("dark");
    show("dark");
    show("light");
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["ios_theme", { dark: false }],
      ["ios_theme", { dark: true }],
      ["ios_theme", { dark: false }],
    ]);
  });

  it("is left to the system until the first Light or Dark", async () => {
    vi.stubGlobal("matchMedia", (media: string) =>
      Object.assign(new EventTarget(), { matches: media.includes("dark") }),
    );
    const show = await load();
    show("system");
    expect(document.documentElement).toHaveClass("dark");
    expect(invoke).not.toHaveBeenCalled();
    show("light");
    // The app now shows the page Light as the system's theme.
    vi.stubGlobal("matchMedia", () =>
      Object.assign(new EventTarget(), { matches: false }),
    );
    show("system");
    expect(document.documentElement).toHaveClass("dark");
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["ios_theme", { dark: false }],
      ["ios_theme", { dark: true }],
    ]);
  });

  it("is up to an app that keeps the choice", async () => {
    document.documentElement.dataset["crofflePreferences"] = "true";
    const { showTheme } = await import("./features/theme/theme");
    showTheme("dark");
    document.documentElement.removeAttribute("data-croffle-preferences");
    expect(document.documentElement).toHaveClass("dark");
    expect(invoke).not.toHaveBeenCalled();
  });

  it("is offered again after a refusal, which the page does not notice", async () => {
    const show = await load();
    vi.mocked(invoke).mockRejectedValueOnce(new Error("refused"));
    show("dark");
    expect(document.documentElement).toHaveClass("dark");
    await refusal();
    show("dark");
    show("dark");
    expect(invoke).toHaveBeenCalledTimes(2);
  });

  it("stays with the page outside the app", async () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    const show = await load();
    show("dark");
    expect(document.documentElement).toHaveClass("dark");
    expect(invoke).not.toHaveBeenCalled();
  });
});

describe("closing the iOS keyboard by touch", () => {
  it("does nothing outside the app", () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    expect(closeKeyboardByTouch()).toBeNull();
    const field = focusedDraft();
    tap(document.body);
    swipeDown(field);
    expect(field).toHaveFocus();
  });

  it("closes on a tap beside the controls", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    tap(add("p"));
    expect(field).not.toHaveFocus();
    expect(field).toHaveValue("A draft");
  });

  it.each(["text", "search", "url", "password", "email", "number"])(
    "closes for a focused %s input",
    (type) => {
      stop = closeKeyboardByTouch();
      const field = add("input");
      field.type = type;
      field.focus();
      swipeDown(field);
      expect(field).not.toHaveFocus();

      field.focus();
      tap(document.body);
      expect(field).not.toHaveFocus();
    },
  );

  it("leaves the focus of anything but a text field", () => {
    stop = closeKeyboardByTouch();
    const box = add("input");
    box.type = "checkbox";
    box.focus();
    tap(document.body);
    expect(box).toHaveFocus();
  });

  it("leaves a tap on a control, a field, or a field's popup to it", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    const icon = add("span", add("button"));
    const list = add("div");
    list.setAttribute("role", "listbox");
    for (const target of [
      field,
      icon,
      add("input"),
      add("label"),
      add("div", list),
    ]) {
      tap(target);
      expect(field).toHaveFocus();
    }
  });

  it("leaves a long press alone, and a drag that follows it", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    const message = add("p");
    tap(message, 600);
    touch("touchStart", message, [[100, 100]]);
    touch("touchMove", message, [[100, 130]], 450);
    touch("touchMove", message, [[100, 200]], 470);
    touch("touchEnd", message, [], 490);
    expect(field).toHaveFocus();
  });

  it.each([
    ["up", swipeUp],
    ["down", swipeDown],
  ])("closes on a swipe %s, on the field or beside it", (_, swiped) => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    swiped(field);
    expect(field).not.toHaveFocus();

    field.focus();
    swiped(document.body);
    expect(field).not.toHaveFocus();
  });

  it("closes while the finger still moves, but on the field only further on", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    touch("touchStart", field, [[100, 200]]);
    touch("touchMove", field, [[100, 175]], 20);
    expect(field).toHaveFocus();
    touch("touchEnd", field, [], 40);

    const message = add("p");
    touch("touchStart", message, [[100, 200]]);
    touch("touchMove", message, [[100, 192]], 20);
    expect(field).toHaveFocus();
    touch("touchMove", message, [[100, 188]], 40);
    expect(field).not.toHaveFocus();
  });

  it("keeps the keyboard on a sideways move", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    for (const target of [field, document.body]) {
      swipe(target, [100, 100], [130, 110], [180, 170]);
      swipe(target, [100, 200], [130, 190], [180, 130]);
    }
    expect(field).toHaveFocus();
  });

  it("never takes over a touch's own effect", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    expect(touch("touchStart", field, [[100, 100]])).toBe(true);
    expect(touch("touchMove", field, [[100, 150]], 20)).toBe(true);
    expect(touch("touchEnd", field, [], 40)).toBe(true);
    expect(field).not.toHaveFocus();
  });

  it("gives up on a second finger and on a canceled touch", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    touch("touchStart", document.body, [[100, 100]]);
    touch(
      "touchStart",
      document.body,
      [
        [100, 100],
        [200, 100],
      ],
      10,
    );
    touch(
      "touchMove",
      document.body,
      [
        [100, 160],
        [200, 160],
      ],
      20,
    );
    touch("touchEnd", document.body, [[100, 160]], 30);
    touch("touchMove", document.body, [[100, 220]], 40);
    touch("touchEnd", document.body, [], 50);
    expect(field).toHaveFocus();

    touch("touchStart", document.body, [[100, 100]]);
    touch("touchCancel", document.body, [], 10);
    touch("touchMove", document.body, [[100, 160]], 20);
    touch("touchEnd", document.body, [], 30);
    expect(field).toHaveFocus();
  });

  it("waits for an input method to finish composing", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    fireEvent.compositionStart(field);
    tap(document.body);
    swipeDown(field);
    expect(field).toHaveFocus();

    fireEvent.compositionEnd(field);
    tap(document.body);
    expect(field).not.toHaveFocus();
  });

  it("does not wait on a composition whose field lost focus", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    fireEvent.compositionStart(field);
    field.blur();
    field.focus();
    tap(document.body);
    expect(field).not.toHaveFocus();
  });

  it("does not swipe while text is selected or the caret is dragged", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    field.setSelectionRange(2, 7);
    swipeDown(field);
    expect(field).toHaveFocus();

    field.setSelectionRange(7, 7);
    touch("touchStart", field, [[100, 100]]);
    touch("touchMove", field, [[100, 120]], 20);
    field.setSelectionRange(3, 3);
    touch("touchMove", field, [[100, 160]], 40);
    touch("touchEnd", field, [], 60);
    expect(field).toHaveFocus();
  });

  it("lets a long draft scroll, and closes on a swipe down from its top", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    Object.defineProperty(field, "scrollHeight", { value: 300 });
    Object.defineProperty(field, "clientHeight", { value: 100 });
    field.scrollTop = 30;
    swipeDown(field);
    swipeUp(field);
    expect(field).toHaveFocus();

    field.scrollTop = 0;
    swipeUp(field);
    expect(field).toHaveFocus();
    swipeDown(field);
    expect(field).not.toHaveFocus();
  });

  it.each([
    ["up", swipeUp],
    ["down", swipeDown],
  ])("closes at once as a list scrolls %s", (_, swiped) => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    const list = add("div");
    list.scrollTop = 200;
    swiped(add("p", list));
    expect(field).not.toHaveFocus();
  });

  it("lets a field's popup scroll", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    const list = add("div");
    list.setAttribute("role", "listbox");
    const option = add("div", list);
    swipeUp(option);
    swipeDown(option);
    expect(field).toHaveFocus();
  });

  it("lets a zoomed page pan", () => {
    vi.stubGlobal("visualViewport", { offsetTop: 0, height: 400, scale: 2 });
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    swipeDown(document.body);
    swipeUp(document.body);
    expect(field).toHaveFocus();
  });

  it("leaves touches a component handles to it", () => {
    stop = closeKeyboardByTouch();
    const field = focusedDraft();
    const handle = add("div");
    handle.style.touchAction = "none";
    const grip = add("span", handle);
    tap(grip);
    swipeDown(grip);
    expect(field).toHaveFocus();

    const row = add("div");
    row.addEventListener("touchmove", (event) => {
      event.preventDefault();
    });
    swipeDown(row);
    expect(field).toHaveFocus();
  });

  it("does not take the focus from a field it moved to meanwhile", () => {
    stop = closeKeyboardByTouch();
    focusedDraft();
    const next = add("input");
    touch("touchStart", document.body, [[100, 100]]);
    next.focus();
    touch("touchEnd", document.body, [], 80);
    expect(next).toHaveFocus();
  });
});
