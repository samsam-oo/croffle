import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { navigate } from "../shell/navigation";
import {
  parseSettingsDetail,
  useSettingsDetail,
  useSettingsSheet,
} from "./detailRoute";

const HEX = "0123456789abcdef".repeat(2);

describe("settings detail addresses", () => {
  it.each([
    [`channels/${HEX}`, HEX, null],
    [`channels/${HEX}/events`, HEX, "events"],
    ["channels/new", "new", null],
    ["channels/new/slack", "new", "slack"],
    ["nodes/3/scopes", "3", "scopes"],
    ["devices/7", "7", null],
    ["ai-accounts/new", "new", null],
    ["ai-accounts/4/edit", "4", "edit"],
    [`mcp/${HEX}`, HEX, "access"],
    [`mcp/${HEX}/signin`, HEX, "signin"],
    [`mcp/${HEX}/edit`, HEX, "edit"],
    ["mcp/new", "new", null],
    ["schedules/7", "7", null],
    ["schedules/7/edit", "7", "edit"],
    ["schedules/new", "new", null],
    ["skills/7", "7", null],
    ["skills/new", "new", null],
    [`integrations/app_${HEX}`, `app_${HEX}`, "access"],
    [`integrations/app_${HEX}/edit`, `app_${HEX}`, "edit"],
  ])("reads %s", (route, id, view) => {
    expect(parseSettingsDetail(route)).toEqual({
      section: route.split("/")[0],
      id,
      view,
    });
  });

  it.each([
    "channels/",
    `channels/${HEX.toUpperCase()}`,
    `channels/${HEX}/`,
    `channels/${HEX}/slack`,
    `channels/${HEX}/access/1`,
    "channels/new/access",
    "nodes/03",
    "nodes/new",
    "devices/9007199254740993",
    "devices/7/edit",
    "ai-accounts/new/edit",
    "mcp/new/edit",
    `integrations/${HEX}`,
    "integrations/new",
    "schedules/07",
    "schedules/new/edit",
    "skills/7/edit",
    "schedules/bots/3",
    "appearance/1",
    "constructor/1",
  ])("refuses %s", (route) => {
    expect(parseSettingsDetail(route)).toBeNull();
  });

  it("does not let work that ends late leave the page opened since", () => {
    window.history.replaceState(null, "", "/settings/mcp/new");
    const { result } = renderHook(() => useSettingsDetail("mcp"));
    const late = result.current.show;

    act(() => {
      navigate("settings", `mcp/${HEX}/signin`);
    });
    act(() => {
      late("f".repeat(32), "access");
    });
    expect(window.location.pathname).toBe(`/settings/mcp/${HEX}/signin`);

    act(() => {
      result.current.show(null, null, "replace");
    });
    expect(window.location.pathname).toBe("/settings/mcp");
    expect(result.current.id).toBeNull();
  });
});

describe("closing a settings sheet", () => {
  const LIST = "/settings/mcp";
  const SHEET = `${LIST}/${HEX}/access`;
  const OTHER = "f".repeat(32);

  /** Runs what goes through the history; `popstate` tells when it did. */
  async function travel(go: () => void) {
    await act(async () => {
      const arrived = new Promise((resolve) => {
        window.addEventListener("popstate", resolve, { once: true });
      });
      go();
      await arrived;
    });
  }

  /** Opens `path` with the page before it in the history. */
  function openAt(path: string) {
    window.history.replaceState(null, "", "/chats");
    window.history.pushState(null, "", path);
    return renderHook(() => useSettingsSheet("mcp"));
  }

  it("goes back once to the list that opened it, also after Forward", async () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const { result } = openAt(LIST);
    act(() => {
      result.current.show(HEX, "access");
    });
    act(() => {
      result.current.show(HEX, "signin", "replace");
    });
    const entries = window.history.length;
    const after = vi.fn();
    await travel(() => {
      result.current.close(after);
      result.current.close();
      expect(after).not.toHaveBeenCalled();
    });
    expect(window.location.pathname).toBe(LIST);
    expect(result.current.id).toBeNull();
    expect(after).toHaveBeenCalledTimes(1);

    await travel(() => {
      window.history.forward();
    });
    expect(result.current.view).toBe("signin");
    await travel(() => {
      result.current.close();
    });
    expect(window.location.pathname).toBe(LIST);
    expect(window.history.length).toBe(entries);
  });

  it.each([
    ["integrations", "mcp", HEX],
    ["integrations/items/mcp", "mcp", HEX],
    ["integrations/items/integrations", "apps", `app_${HEX}`],
    ["mcp/items/mcp", "apps", `app_${HEX}`],
  ] as const)(
    "returns to %s after closing %s on the shared page",
    async (list, sheet, id) => {
      vi.stubGlobal("matchMedia", () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }));
      window.history.replaceState(null, "", `/settings/${list}`);
      const { result } = renderHook(() => ({
        mcp: useSettingsSheet("mcp"),
        apps: useSettingsSheet("integrations"),
      }));
      act(() => {
        result.current[sheet].show(id, "access");
      });
      expect(result.current[sheet].id).toBe(id);
      await travel(() => {
        result.current[sheet].close();
      });
      expect(window.location.pathname).toBe(`/settings/${list}`);
      expect(result.current[sheet].id).toBeNull();
    },
  );

  it("closes a desktop sheet to its exact caller without adding an entry", () => {
    window.history.replaceState(null, "", "/settings/integrations/items/mcp");
    const { result } = renderHook(() => useSettingsSheet("mcp"));
    const entries = window.history.length;
    act(() => {
      result.current.show(HEX, "access");
    });
    expect(window.location.pathname).toBe(SHEET);
    const after = vi.fn();
    act(() => {
      result.current.close(after);
    });
    expect(window.location.pathname).toBe("/settings/integrations/items/mcp");
    expect(result.current.id).toBeNull();
    expect(after).toHaveBeenCalledTimes(1);
    expect(window.history.length).toBe(entries);
  });

  it("keeps a desktop sheet temporary after resizing to a phone", () => {
    const { result, rerender } = openAt(LIST);
    const entries = window.history.length;
    act(() => {
      result.current.show(HEX, "access");
    });
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    rerender();
    act(() => {
      result.current.close();
    });
    expect(window.location.pathname).toBe(LIST);
    expect(result.current.id).toBeNull();
    expect(window.history.length).toBe(entries);
  });

  it("replaces what a link or a reload opened", () => {
    const linked = openAt(SHEET);
    let entries = window.history.length;
    act(() => {
      linked.result.current.close();
    });
    expect(window.location.pathname).toBe(LIST);
    expect(window.history.length).toBe(entries);

    act(() => {
      linked.result.current.show(HEX, "access");
    });
    linked.unmount();
    entries = window.history.length;
    // The entry stays as it was; only the page is another one.
    const reloaded = renderHook(() => useSettingsSheet("mcp"));
    act(() => {
      reloaded.result.current.close();
    });
    expect(window.location.pathname).toBe(LIST);
    expect(window.history.length).toBe(entries);
  });

  it("does not go back to another entry than the list", async () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const { result } = openAt(LIST);
    act(() => {
      result.current.show(HEX, "access");
    });
    act(() => {
      navigate("settings", `mcp/${OTHER}/access`);
    });
    act(() => {
      navigate("settings", `mcp/${HEX}/access`);
    });
    act(() => {
      result.current.close();
    });
    expect(window.location.pathname).toBe(LIST);
    await travel(() => {
      window.history.back();
    });
    expect(result.current.id).toBe(OTHER);
  });

  it("leaves the page opened since alone when work ends late", () => {
    const { result } = openAt(LIST);
    act(() => {
      result.current.show(HEX, "access");
    });
    const late = result.current.close;
    act(() => {
      navigate("settings", `mcp/${OTHER}/access`);
    });
    const after = vi.fn();
    act(() => {
      late(after);
    });
    expect(result.current.id).toBe(OTHER);
    expect(after).toHaveBeenCalledTimes(1);
  });
});
