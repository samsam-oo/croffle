import { afterEach, describe, expect, it, vi } from "vitest";

import {
  defaultBindings,
  shortcutCommand,
  SHORTCUTS,
  usKey,
  type Binding,
  type Shortcut,
} from "../../ui";
import {
  bindingsLeft,
  browserUses,
  commandsWith,
  pressedBinding,
  refusalOf,
  type Keys,
  type Platform,
} from "./shortcutRules";

const MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0)";

const PLATFORMS = {
  "Mac browser": { apple: true, app: false },
  "Mac app": { apple: true, app: true },
  browser: { apple: false, app: false },
  app: { apple: false, app: true },
} as const satisfies Readonly<Record<string, Platform>>;

/** Such as `Mod+Shift+KeyK`. */
function binding(text: string): Binding {
  const held = text.split("+");
  const code = held.pop() ?? "";
  return {
    key: usKey(code) ?? "",
    code,
    mod: held.includes("Mod"),
    ctrl: held.includes("Ctrl"),
    alt: held.includes("Alt"),
    shift: held.includes("Shift"),
    either: held.includes("Either"),
  };
}

function usual(name: Shortcut): Keys {
  return {
    bindings: defaultBindings(name),
    digits: shortcutCommand(name).digits === true,
  };
}

function keys(text: string, digits = false): Keys {
  return { bindings: [binding(text)], digits };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("refusalOf", () => {
  it.each([
    ["KeyK", "browser", "modifier"],
    ["Shift+KeyK", "browser", "modifier"],
    ["Shift+ArrowUp", "Mac app", "modifier"],
    ["Space", "app", "modifier"],
    ["Shift+Space", "Mac app", "modifier"],
    ["Alt+Shift+Space", "Mac app", null],
    ["Mod+Alt+Space", "app", null],
    ["F4", "browser", null],
    ["Shift+F4", "app", null],
    ["F2", "app", "fixed"],
    ["Shift+F10", "Mac app", "fixed"],
    ["Alt+KeyK", "Mac browser", "types"],
    ["Alt+Shift+Slash", "Mac app", "types"],
    ["Alt+KeyK", "browser", null],
    ["Alt+ArrowUp", "Mac browser", null],
    ["Mod+Alt+KeyK", "Mac browser", null],
    ["Ctrl+KeyK", "Mac browser", null],
    ["Mod+KeyC", "browser", "editing"],
    ["Mod+Shift+KeyV", "Mac app", "editing"],
    ["Mod+Shift+KeyC", "browser", null],
    ["Mod+KeyY", "app", "editing"],
    ["Mod+KeyY", "Mac app", null],
    ["Alt+Shift+ArrowLeft", "Mac app", "editing"],
    ["Mod+Home", "app", "editing"],
    ["Mod+ArrowUp", "Mac browser", "editing"],
    ["Mod+KeyQ", "Mac app", "system"],
    ["Mod+KeyQ", "app", null],
    ["Mod+Alt+KeyH", "Mac browser", "system"],
    ["Mod+Shift+Digit4", "Mac browser", "system"],
    ["Mod+Shift+Digit4", "browser", null],
    ["Mod+Ctrl+KeyF", "Mac app", "system"],
    ["Ctrl+ArrowUp", "Mac app", "system"],
    ["Alt+F4", "app", "system"],
    ["Mod+Alt+ArrowUp", "browser", "system"],
    ["Mod+Alt+KeyT", "browser", "system"],
    ["Mod+KeyN", "browser", "browser"],
    ["Mod+Shift+KeyP", "Mac browser", "browser"],
    ["Mod+PageUp", "browser", "browser"],
    ["Ctrl+PageDown", "Mac browser", "browser"],
    ["F11", "browser", "browser"],
    ["Mod+KeyN", "app", null],
    ["F11", "app", null],
    ["Mod+KeyW", "app", null],
    // The app's own menu closes the window.
    ["Mod+KeyW", "Mac app", "system"],
  ] as const)("%s in a %s: %s", (text, platform, refusal) => {
    expect(refusalOf(binding(text), PLATFORMS[platform])).toBe(refusal);
  });

  it.each(["F4", "Shift+F4"])(
    "requires a modifier for %s only for global shortcuts",
    (text) => {
      expect(refusalOf(binding(text), { ...PLATFORMS.app, global: true })).toBe(
        "modifier",
      );
      expect(refusalOf(binding(text), PLATFORMS.app)).toBeNull();
    },
  );

  it.each([
    ["Mod+Equal", "fixed"],
    ["Mod+Shift+Equal", "fixed"],
    ["Mod+Minus", "fixed"],
    ["Mod+Digit0", "fixed"],
    ["Mod+Alt+Minus", null],
    ["Mod+Digit9", null],
  ])("keeps the keys of an app that zooms the page: %s", (text, refusal) => {
    const app = PLATFORMS["Mac app"];
    expect(refusalOf(binding(text), { ...app, zooms: true })).toBe(refusal);
    expect(refusalOf(binding(text), app)).toBeNull();
  });

  it("looks at each of the nine digits", () => {
    const digits = binding("Mod+Shift+Digit1");
    expect(refusalOf(digits, PLATFORMS["Mac app"], true)).toBe("system");
    expect(refusalOf(digits, PLATFORMS.app, true)).toBeNull();
  });
});

it.each([
  ["Mod+KeyR", true],
  ["Mod+Digit1", true],
  ["Mod+Shift+KeyI", true],
  ["Alt+KeyD", true],
  ["F5", true],
  ["Mod+KeyK", false],
  ["F4", false],
])("notes that a browser uses %s too: %s", (text, used) => {
  expect(browserUses(binding(text), PLATFORMS.browser)).toBe(used);
  expect(browserUses(binding(text), PLATFORMS.app)).toBe(false);
});

describe("pressedBinding", () => {
  const press = (
    code: string,
    key: string,
    init: KeyboardEventInit = { ctrlKey: true },
  ) => new KeyboardEvent("keydown", { code, key, ...init });

  it.each([
    ["the letter of another layout", "KeyY", "z", "Z"],
    ["the place for Hangul", "KeyK", "ㅏ", "K"],
    ["the sign of another layout", "KeyQ", "'", "'"],
    ["the digit of a layout with signs there", "Digit1", "&", "1"],
    ["Space by its name", "Space", " ", "Space"],
  ])("takes %s", (_, code, key, taken) => {
    expect(pressedBinding(press(code, key), false, false)).toEqual({
      key: taken,
      code,
      mod: true,
    });
  });

  it("names a sign without what Shift makes of it", () => {
    const event = press("Comma", "<", { metaKey: true, shiftKey: true });
    expect(pressedBinding(event, false, true)).toEqual({
      key: ",",
      code: "Comma",
      mod: true,
      shift: true,
    });
  });

  it("takes any digit for all nine", () => {
    const seven = press("Digit7", "7", { altKey: true });
    expect(pressedBinding(seven, true, false)).toEqual({
      key: "1",
      code: "Digit1",
      alt: true,
    });
    expect(pressedBinding(press("KeyK", "k"), true, false)).toBe("digit");
  });

  it("waits for more than modifiers and refuses other keys", () => {
    expect(
      pressedBinding(press("ControlLeft", "Control"), false, false),
    ).toBeNull();
    expect(pressedBinding(press("Tab", "Tab"), false, false)).toBe("unknown");
    const logo = press("KeyK", "k", { metaKey: true });
    expect(pressedBinding(logo, false, false)).toBe("system");
  });
});

describe("conflicts", () => {
  it.each([
    ["Mac", MAC, true],
    ["others", "Mozilla/5.0 (X11; Linux x86_64)", false],
  ])("has none between the usual keys on %s", (_, userAgent, apple) => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(userAgent);
    for (const name of SHORTCUTS) {
      expect(commandsWith(name, usual(name), usual, apple)).toEqual([]);
    }
  });

  it("tells Ctrl from Command on Apple systems only", () => {
    const wanted = keys("Ctrl+KeyK");
    expect(commandsWith("stop", wanted, usual, false)).toEqual(["searchChats"]);
    expect(commandsWith("stop", wanted, usual, true)).toEqual([]);
  });

  it("finds a digit among the nine", () => {
    expect(commandsWith("stop", keys("Alt+Digit4"), usual, false)).toEqual([
      "numberedChat",
    ]);
    expect(
      commandsWith(
        "numberedChat",
        keys("Mod+Shift+Digit1", true),
        usual,
        false,
      ),
    ).toEqual(["quote"]);
  });

  it("lets the search of Settings share its keys", () => {
    expect(commandsWith("stop", keys("Mod+KeyF"), usual, false)).toEqual([]);
    expect(
      commandsWith("searchSettings", keys("Mod+KeyK"), usual, false),
    ).toEqual([]);
  });

  it("takes only the shared one of several bindings", () => {
    expect(bindingsLeft(usual("newChat"), keys("Mod+KeyN"), false)).toEqual([
      { key: "O", code: "KeyO", mod: true, shift: true },
    ]);
    expect(bindingsLeft(keys("Either+KeyF"), keys("Mod+KeyF"), true)).toEqual(
      [],
    );
  });
});
