import { invoke } from "@tauri-apps/api/core";
import {
  act,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { setLocale } from "../../i18n";
import { changeShortcuts, resetShortcuts } from "../../ui";
import { ShortcutsPage } from "./ShortcutsPage";
import { useQuickChatShortcut } from "./useQuickChatShortcut";

vi.mock(import("@tauri-apps/api/core"), async (importOriginal) => ({
  ...(await importOriginal()),
  invoke: vi.fn(),
}));

beforeEach(() => {
  vi.stubGlobal("isTauri", true);
  document.documentElement.dataset["croffleQuickChat"] = "windows";
  resetShortcuts();
  localStorage.clear();
  vi.mocked(invoke).mockReset().mockResolvedValue(undefined);
});

afterEach(async () => {
  delete document.documentElement.dataset["croffleQuickChat"];
  delete document.documentElement.dataset["croffleQuickWindow"];
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  await setLocale("en");
});

it("restores the saved shortcut on pairing, and applies removal and reset", async () => {
  changeShortcuts({
    quickChat: [{ key: "Space", code: "Space", ctrl: true, shift: true }],
  });
  const { rerender } = renderHook(
    ({ enabled }) => useQuickChatShortcut(enabled),
    { initialProps: { enabled: false } },
  );
  expect(invoke).not.toHaveBeenCalled();
  rerender({ enabled: true });
  await waitFor(() => {
    expect(invoke).toHaveBeenLastCalledWith("set_quick_chat_shortcut", {
      binding: {
        code: "Space",
        ctrl: true,
        alt: false,
        shift: true,
        meta: false,
      },
    });
  });

  act(() => {
    changeShortcuts({ quickChat: [] });
  });
  await waitFor(() => {
    expect(invoke).toHaveBeenLastCalledWith("set_quick_chat_shortcut", {
      binding: null,
    });
  });

  act(() => {
    resetShortcuts();
  });
  await waitFor(() => {
    expect(invoke).toHaveBeenLastCalledWith("set_quick_chat_shortcut", {
      binding: {
        code: "Space",
        ctrl: true,
        alt: true,
        shift: false,
        meta: false,
      },
    });
  });
});

it.each([
  ["macos", "Windows NT 10.0", false, true],
  ["windows", "Macintosh", true, false],
] as const)(
  "registers the %s default regardless of the user agent",
  async (platform, agent, ctrl, shift) => {
    document.documentElement.dataset["croffleQuickChat"] = platform;
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(agent);
    renderHook(() => useQuickChatShortcut(true));
    await waitFor(() => {
      expect(invoke).toHaveBeenLastCalledWith("set_quick_chat_shortcut", {
        binding: {
          code: "Space",
          ctrl,
          alt: true,
          shift,
          meta: false,
        },
      });
    });
  },
);

it("maps Command and Control independently on macOS", async () => {
  document.documentElement.dataset["croffleQuickChat"] = "macos";
  changeShortcuts({
    quickChat: [{ key: "K", code: "KeyK", mod: true, ctrl: true }],
  });
  renderHook(() => useQuickChatShortcut(true));
  await waitFor(() => {
    expect(invoke).toHaveBeenLastCalledWith("set_quick_chat_shortcut", {
      binding: {
        code: "KeyK",
        ctrl: true,
        alt: false,
        shift: false,
        meta: true,
      },
    });
  });
});

it.each([
  [undefined, true, false],
  ["macos", false, false],
  ["linux", true, false],
  ["windows", true, true],
] as const)(
  "does not register outside the capable main app (%s, %s, %s)",
  (platform, native, secondary) => {
    vi.stubGlobal("isTauri", native);
    if (platform === undefined) {
      delete document.documentElement.dataset["croffleQuickChat"];
    } else {
      document.documentElement.dataset["croffleQuickChat"] = platform;
    }
    if (secondary) {
      document.documentElement.dataset["croffleQuickWindow"] = "true";
    }
    const { result } = renderHook(() => useQuickChatShortcut(true));
    expect(invoke).not.toHaveBeenCalled();
    expect(result.current).toBeNull();
  },
);

it("shows an OS refusal in the hook and beside the row, then clears it on rebind", async () => {
  vi.mocked(invoke).mockRejectedValueOnce(new Error("private OS detail"));
  const { result } = renderHook(() => useQuickChatShortcut(true));
  render(<ShortcutsPage />);
  const error =
    "Your system refused the Quick chat shortcut. Try different keys.";
  await waitFor(() => {
    expect(result.current).toBe(error);
    expect(screen.getByRole("alert")).toHaveTextContent(error);
  });
  expect(screen.queryByText("private OS detail")).toBeNull();
  // Rendering Settings only observes the one registration owned by the app.
  expect(invoke).toHaveBeenCalledTimes(1);

  await act(async () => {
    await setLocale("ko");
  });
  expect(result.current).toBe(
    "시스템에서 빠른 채팅 단축키를 허용하지 않았어요. 다른 키로 바꿔 주세요.",
  );
  expect(screen.getByRole("alert")).toHaveTextContent(result.current ?? "");

  act(() => {
    changeShortcuts({
      quickChat: [{ key: "K", code: "KeyK", mod: true, alt: true }],
    });
  });
  await waitFor(() => {
    expect(result.current).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

it("ignores a late refusal for keys that were already replaced", async () => {
  let rejectOld: (reason: Error) => void = () => {
    throw new Error("registration has not started");
  };
  const old = new Promise<unknown>((_resolve, reject) => {
    rejectOld = reject;
  });
  vi.mocked(invoke).mockReturnValueOnce(old);
  const { result } = renderHook(() => useQuickChatShortcut(true));
  act(() => {
    changeShortcuts({
      quickChat: [{ key: "K", code: "KeyK", mod: true, alt: true }],
    });
  });
  await act(async () => {
    rejectOld(new Error("old registration refused"));
    await expect(old).rejects.toThrow("old registration refused");
  });
  expect(result.current).toBeNull();
});
