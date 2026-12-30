import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { useEngine, type Engine } from "../connection";
import { QuickChatRoot } from "./QuickChatRoot";

vi.mock(import("../connection"), async (importOriginal) => ({
  ...(await importOriginal()),
  useEngine: vi.fn(),
}));

const connection: Engine = {
  status: "unpaired",
  error: null,
  deviceId: 0n,
  key: "",
  bots: [],
  nodes: [],
  defaultBrowser: false,
  devices: [],
  events: [],
  pair: vi.fn(),
  disconnect: vi.fn(),
  send: vi.fn(() => false),
  decide: vi.fn(),
  cancel: vi.fn(() => Promise.resolve(false)),
  grant: vi.fn(),
  revoke: vi.fn(),
  createBot: vi.fn(),
  refresh: vi.fn(),
};

beforeEach(() => {
  vi.mocked(useEngine).mockReturnValue(connection);
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
});

afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

it("directs an unpaired quick window to the main app without pairing or notification commands", async () => {
  const native = vi.fn(() => null);
  mockIPC(native);
  render(<QuickChatRoot />);
  expect(screen.getByRole("alert")).toHaveTextContent("pair this device");
  expect(screen.queryByRole("textbox")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Open croffle" }));
  expect(native.mock.calls).toEqual([
    ["quick_chat_window", { action: "open" }],
  ]);
  expect(connection.pair).not.toHaveBeenCalled();
  expect(connection.disconnect).not.toHaveBeenCalled();
});

it("keeps a key-store failure actionable even if opening the main app also fails", async () => {
  vi.mocked(useEngine).mockReturnValue({
    ...connection,
    error: "The device key could not be read.",
  });
  mockIPC(() => Promise.reject(new Error("unavailable")));
  render(<QuickChatRoot />);
  expect(screen.getByRole("alert")).toHaveTextContent(
    "device key could not be read",
  );
  await userEvent.click(screen.getByRole("button", { name: "Open croffle" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Try Open in app again",
  );
  expect(screen.getByRole("button", { name: "Open croffle" })).toBeEnabled();
});
