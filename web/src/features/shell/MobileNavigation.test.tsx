import { invoke } from "@tauri-apps/api/core";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Settings } from "lucide-react";
import { afterEach, expect, it, vi } from "vitest";

import { NavigationButton } from "./MobileNavigation";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

afterEach(() => {
  document.documentElement.removeAttribute("data-croffle-ios");
  vi.mocked(invoke).mockReset();
});

function settingsTab() {
  const user = userEvent.setup();
  const navigate = vi.fn();
  const tab = (current: boolean) => (
    <NavigationButton
      icon={Settings}
      label="Settings"
      current={current}
      onClick={navigate}
    />
  );
  const { rerender } = render(tab(false));
  return {
    navigate,
    showSettings: () => {
      rerender(tab(true));
    },
    tap: () =>
      user.pointer({
        keys: "[TouchA]",
        target: screen.getByRole("button", { name: "Settings" }),
      }),
  };
}

it("gives one short vibration per tap, including a reselect, not on page changes", async () => {
  const vibrate = vi.fn<(duration: number) => boolean>().mockReturnValue(true);
  vi.stubGlobal("navigator", { vibrate });
  const tab = settingsTab();
  expect(vibrate).not.toHaveBeenCalled();

  await tab.tap();
  expect(vibrate).toHaveBeenCalledOnce();
  tab.showSettings();
  expect(vibrate).toHaveBeenCalledOnce();
  await tab.tap();
  expect(vibrate).toHaveBeenCalledTimes(2);
  for (const [duration] of vibrate.mock.calls) {
    expect(duration).toBeGreaterThan(0);
    expect(duration).toBeLessThanOrEqual(20);
  }
  expect(invoke).not.toHaveBeenCalled();
  expect(tab.navigate).toHaveBeenCalledTimes(2);
});

it("uses only the iOS selection haptic on each tap, even if the app refuses it", async () => {
  document.documentElement.dataset["croffleIos"] = "true";
  vi.mocked(invoke).mockRejectedValue(new Error("refused"));
  const vibrate = vi.fn();
  vi.stubGlobal("navigator", { vibrate });
  const tab = settingsTab();
  expect(invoke).not.toHaveBeenCalled();

  await tab.tap();
  expect(invoke).toHaveBeenCalledExactlyOnceWith("ios_haptic", {
    kind: "selection",
  });
  tab.showSettings();
  expect(invoke).toHaveBeenCalledOnce();
  await tab.tap();
  expect(invoke).toHaveBeenCalledTimes(2);
  expect(invoke).toHaveBeenLastCalledWith("ios_haptic", { kind: "selection" });
  expect(vibrate).not.toHaveBeenCalled();
  expect(tab.navigate).toHaveBeenCalledTimes(2);
});

it("does not request vibration on a non-touch desktop", async () => {
  const vibrate = vi.fn();
  vi.stubGlobal("navigator", { maxTouchPoints: 0, vibrate });
  const user = userEvent.setup();
  const tab = settingsTab();

  await user.click(screen.getByRole("button", { name: "Settings" }));
  expect(tab.navigate).toHaveBeenCalledOnce();
  expect(vibrate).not.toHaveBeenCalled();
  expect(invoke).not.toHaveBeenCalled();
});

it.each(["SecurityError", "NotAllowedError"])(
  "still navigates when the browser blocks vibration with %s",
  async (name) => {
    const vibrate = vi.fn(() => {
      throw new DOMException("denied", name);
    });
    vi.stubGlobal("navigator", { maxTouchPoints: 1, vibrate });
    const tab = settingsTab();

    await tab.tap();
    expect(vibrate).toHaveBeenCalledOnce();
    expect(tab.navigate).toHaveBeenCalledOnce();
    expect(invoke).not.toHaveBeenCalled();
  },
);

it.each([
  ["unavailable", {}],
  ["declined", { vibrate: () => false }],
] as const)("still navigates when vibration is %s", async (_, browser) => {
  vi.stubGlobal("navigator", browser);
  const tab = settingsTab();
  await tab.tap();
  expect(tab.navigate).toHaveBeenCalledOnce();
  expect(invoke).not.toHaveBeenCalled();
});
