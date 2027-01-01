// @vitest-environment-options {"url":"https://engine.example.com/"}
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  browserPushSupported,
  checkBrowserPush,
  disableBrowserPush,
  enableBrowserPush,
} from "../../browserPush";
import { disconnectNotifications } from "./notificationPlatform";
import { NotificationsPage } from "./NotificationsPage";
import { useNotifications } from "./useNotifications";

vi.mock(import("../../browserPush"), () => ({
  browserPushSupported: vi.fn(),
  checkBrowserPush: vi.fn(),
  enableBrowserPush: vi.fn(),
  disableBrowserPush: vi.fn(),
}));

const KEY = "fake-device-key-for-tests-only";
const ALERTS = { name: "Notify this device" };

function Page({ online = true }: { readonly online?: boolean }) {
  return (
    <NotificationsPage
      notifications={useNotifications(KEY, online)}
      engineKey={KEY}
      online={online}
      events={undefined}
    />
  );
}

beforeEach(() => {
  vi.stubGlobal("fetch", (path: string) =>
    Promise.resolve(
      Response.json(
        path === "/api/notifications/security"
          ? { enabled: false }
          : {
              important: true,
              replies: false,
              scheduled: false,
              phone_after: 3,
              chats: {},
            },
      ),
    ),
  );
  vi.mocked(browserPushSupported).mockReset().mockReturnValue(true);
  vi.mocked(checkBrowserPush).mockReset().mockResolvedValue(false);
  vi.mocked(enableBrowserPush).mockReset().mockResolvedValue(true);
  vi.mocked(disableBrowserPush).mockReset().mockResolvedValue(undefined);
});

describe("HTTPS Web Push", () => {
  it("checks without prompting, enables inside the click and opts out even offline", async () => {
    const view = render(<Page />);
    const control = await screen.findByRole("switch", ALERTS);
    expect(control).not.toBeChecked();
    expect(enableBrowserPush).not.toHaveBeenCalled();
    fireEvent.click(control);
    // A queued invocation would lose the browser's user activation.
    expect(enableBrowserPush).toHaveBeenCalledExactlyOnceWith(KEY);
    await waitFor(() => {
      expect(control).toBeEnabled();
    });
    expect(control).toBeChecked();
    view.rerender(<Page online={false} />);
    fireEvent.click(control);
    await waitFor(() => {
      expect(control).toBeDisabled();
      expect(control).not.toBeChecked();
    });
    expect(disableBrowserPush).toHaveBeenCalledExactlyOnceWith(KEY);
    view.rerender(<Page />);
    await waitFor(() => {
      expect(control).toBeEnabled();
    });
    expect(enableBrowserPush).toHaveBeenCalledOnce();
  });

  it("explains denied permission and retries only when asked", async () => {
    vi.mocked(enableBrowserPush).mockRejectedValueOnce(new Error("denied"));
    render(<Page />);
    const control = await screen.findByRole("switch", ALERTS);
    fireEvent.click(control);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Allow notifications for this site in your browser settings",
    );
    expect(control).not.toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(enableBrowserPush).toHaveBeenCalledTimes(2);
    await waitFor(() => {
      expect(control).toBeEnabled();
      expect(control).toBeChecked();
    });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not prompt after an unavailable check; explains failed Safari setup", async () => {
    vi.mocked(checkBrowserPush).mockRejectedValueOnce(new Error("unavailable"));
    vi.mocked(enableBrowserPush).mockRejectedValueOnce(
      new Error("unavailable"),
    );
    render(<Page />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not check Web Push",
    );
    expect(screen.queryByRole("switch", ALERTS)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    const control = await screen.findByRole("switch", ALERTS);
    expect(enableBrowserPush).not.toHaveBeenCalled();
    fireEvent.click(control);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "CROFFLE_WEB_PUSH_SUBJECT",
    );
    expect(control).not.toBeChecked();
  });

  it("shows unsupported browsers how to get notifications instead", async () => {
    vi.mocked(browserPushSupported).mockReturnValue(false);
    render(<Page />);
    expect(await screen.findByRole("switch", ALERTS)).toBeDisabled();
    expect(screen.getByRole("alert")).toHaveTextContent("Home Screen");
    expect(checkBrowserPush).not.toHaveBeenCalled();
    expect(enableBrowserPush).not.toHaveBeenCalled();
  });

  it("sends a test by Web Push and explains a missing setup", async () => {
    vi.mocked(checkBrowserPush).mockResolvedValue(true);
    const outcomes: unknown[] = [
      { result: "sent", generic: false },
      { result: "not_configured" },
    ];
    const tests: unknown[] = [];
    const settings = fetch;
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/notifications")
        return Promise.resolve(
          Response.json({ gateway: null, enabled: false, test: true }),
        );
      if (path !== "/api/notifications/test") return settings(path, init);
      tests.push(init.body);
      return Promise.resolve(Response.json(outcomes.shift()));
    });
    render(<Page />);
    expect(await screen.findByRole("switch", ALERTS)).toBeChecked();
    const send = screen.getByRole("button", {
      name: "Send a test notification",
    });
    fireEvent.click(send);
    await waitFor(() => {
      expect(screen.getByRole("status")).toHaveTextContent(
        "Test sent. If it does not appear soon",
      );
    });
    fireEvent.click(send);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "only over HTTPS",
    );
    expect(tests).toEqual(['{"web":true}', '{"web":true}']);
  });

  it("ends push for the old key when the device is revoked", () => {
    disconnectNotifications(KEY, true);
    expect(disableBrowserPush).toHaveBeenCalledExactlyOnceWith(KEY);
    expect(enableBrowserPush).not.toHaveBeenCalled();
  });
});
