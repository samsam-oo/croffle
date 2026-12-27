import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { beforeEach, expect, it, onTestFinished, vi } from "vitest";

import { openSecurely } from "../../test/origin";
import { PairingPage } from "./PairingPage";
import { readQrPhoto, scanQr } from "./scan";

vi.mock(import("./scan"), () => ({ scanQr: vi.fn(), readQrPhoto: vi.fn() }));

const ORIGIN = "https://engine.example.com";
const TOKEN = "ab".repeat(32);
const LINK = `${ORIGIN}/#pair=${TOKEN}`;
const PHOTO = new File(["test photo"], "code.png", { type: "image/png" });

beforeEach(() => {
  openSecurely(ORIGIN);
  vi.mocked(scanQr).mockReset();
  vi.mocked(readQrPhoto).mockReset();
});

function show() {
  const user = userEvent.setup();
  const pair = vi.fn();
  const stop = vi.fn();
  vi.mocked(scanQr).mockReturnValue(stop);
  const { unmount } = render(
    <StrictMode>
      <PairingPage
        pairing={false}
        error={null}
        connecting={false}
        onPair={pair}
        corner={null}
      />
    </StrictMode>,
  );
  return { user, pair, stop, unmount };
}

function button(name: string) {
  return screen.getByRole("button", { name });
}

function camera() {
  const call = vi.mocked(scanQr).mock.lastCall;
  if (!call) throw new Error("Camera not started");
  return call[1];
}

it("waits for a scan request, then shows only the server until confirmation", async () => {
  const { user, pair, stop } = show();
  expect(scanQr).not.toHaveBeenCalled();
  await user.click(button("Scan QR code"));
  expect(screen.getByLabelText("Camera preview")).toBeVisible();
  await waitFor(() => {
    expect(button("Cancel")).toHaveFocus();
  });
  act(() => {
    camera()({ text: LINK });
  });
  expect(stop).toHaveBeenCalledOnce();
  expect(screen.queryByLabelText("Camera preview")).toBeNull();
  expect(screen.getByRole("dialog")).toHaveTextContent(ORIGIN);
  expect(document.body.innerHTML).not.toContain(TOKEN);
  expect(window.location.href).toBe(`${ORIGIN}/`);
  expect(pair).not.toHaveBeenCalled();
  await user.click(button("Pair device"));
  expect(pair).toHaveBeenCalledExactlyOnceWith(LINK);
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("returns focus after cancelling, and releases the camera on leaving", async () => {
  const { user, pair, stop, unmount } = show();
  const scan = button("Scan QR code");
  await user.click(scan);
  await user.keyboard("{Escape}");
  await waitFor(() => {
    expect(scan).toHaveFocus();
  });
  expect(stop).toHaveBeenCalledOnce();
  await user.click(scan);
  act(() => {
    camera()({ error: "cancelled" });
  });
  expect(screen.queryByRole("alert")).toBeNull();
  await user.click(scan);
  unmount();
  expect(stop).toHaveBeenCalledTimes(3);
  expect(pair).not.toHaveBeenCalled();
});

it("rejects foreign origins and anything but the exact device-link shape before pairing", async () => {
  const { user, pair } = show();
  for (const text of [
    `https://other.example.com/#pair=${TOKEN}`,
    `${ORIGIN}:8080/#pair=${TOKEN}`,
    LINK.replace("https:", "http:"),
    LINK.replace("//", "//person@"),
    `${ORIGIN}/chats/people#friend=bo_here@chat.example.com`,
    `${ORIGIN}/settings/../#pair=${TOKEN}`,
    `${ORIGIN}/?next=#pair=${TOKEN}`,
    LINK.slice(0, -1),
    `${LINK}\n`,
    TOKEN,
  ]) {
    await user.click(button("Scan QR code"));
    act(() => {
      camera()({ text });
    });
    expect(screen.getByRole("alert")).toHaveTextContent(
      /different server|not a pairing code/i,
    );
    expect(document.body.innerHTML).not.toContain(TOKEN);
    expect(window.location.href).toBe(`${ORIGIN}/`);
    expect(screen.queryByRole("button", { name: "Pair device" })).toBeNull();
  }
  expect(pair).not.toHaveBeenCalled();
});

it("keeps the manual link path available when camera permission is denied", async () => {
  const { user, pair } = show();
  await user.click(button("Scan QR code"));
  act(() => {
    camera()({ error: "denied" });
  });
  expect(screen.getByRole("alert")).toHaveTextContent(/camera access denied/i);
  expect(button("Use a photo")).toBeEnabled();
  await user.click(button("Paste a link"));
  const input = screen.getByRole("textbox", { name: "Pairing link or token" });
  expect(input).toHaveFocus();
  await user.paste(TOKEN);
  await user.click(button("Pair device"));
  expect(pair).toHaveBeenCalledExactlyOnceWith(TOKEN);
});

it("on Android, discards a cancelled photo even if it finishes after a newer scan", async () => {
  document.documentElement.dataset["croffleAndroid"] = "true";
  onTestFinished(() => {
    document.documentElement.removeAttribute("data-croffle-android");
  });
  const { user, pair } = show();
  await user.click(button("Scan QR code"));
  act(() => {
    camera()({ error: "unavailable" });
  });
  expect(screen.getByRole("alert")).toHaveTextContent(/camera unavailable/i);
  let finish: (value: string) => void;
  const first = new Promise<string>((resolve) => {
    finish = resolve;
  });
  vi.mocked(readQrPhoto)
    .mockReturnValueOnce(first)
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce(LINK);
  const upload = () =>
    user.upload(screen.getByLabelText("QR code photo"), PHOTO);
  await upload();
  await user.click(button("Cancel"));
  await upload();
  expect(screen.getByRole("alert")).toHaveTextContent(/couldn’t read/i);
  await upload();
  expect(screen.getByRole("dialog")).toHaveTextContent(
    "encrypted on this device",
  );
  await act(async () => {
    finish(`${ORIGIN}/#pair=${"cd".repeat(32)}`);
    await first;
  });
  expect(pair).not.toHaveBeenCalled();
  await user.click(button("Pair device"));
  expect(pair).toHaveBeenCalledExactlyOnceWith(LINK);
});
