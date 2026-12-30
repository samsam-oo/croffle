import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent } from "../connection";
import { NotificationCategories } from "../inbox/preferences";
import { AccountPreference } from "./AccountPreference";
import { alertPreferences, autoOrganize, securityNotifications } from "./api";
import { NotificationsPage } from "./NotificationsPage";
import type { Notifications } from "./useNotifications";

function preference({
  key = "first",
  online = true,
  events = [],
}: {
  key?: string;
  online?: boolean;
  events?: readonly ChatEvent[];
} = {}) {
  return (
    <AccountPreference
      engineKey={key}
      online={online}
      events={events}
      setting="chats.auto_organize"
      request={autoOrganize}
      id="auto-topic"
      label="Auto-organize new chats"
      description=""
    />
  );
}

function deferred() {
  let finish: (value: Response) => void;
  const promise = new Promise<Response>((resolve) => {
    finish = resolve;
  });
  return {
    promise,
    resolve(value: Response) {
      finish(value);
    },
  };
}

it("does not invent an enabled default when loading fails, and retries the read", async () => {
  const user = userEvent.setup();
  const fetch = vi
    .fn()
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValue(Response.json({ enabled: true }));
  vi.stubGlobal("fetch", fetch);
  render(preference());
  const choice = screen.getByRole("switch", {
    name: "Auto-organize new chats",
  });
  expect(choice).not.toBeChecked();
  expect(choice).toBeDisabled();
  await user.click(await screen.findByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(choice).toBeChecked();
    expect(choice).toBeEnabled();
  });
  expect(
    fetch.mock.calls.map((call) => (call[1] as RequestInit).method),
  ).toEqual(["GET", "GET"]);
});

it("keeps a confirmed choice after a failed save and retries the exact attempted value", async () => {
  const user = userEvent.setup();
  const fetch = vi
    .fn()
    .mockResolvedValueOnce(Response.json({ enabled: true }))
    .mockRejectedValueOnce(new Error("save"))
    .mockResolvedValueOnce(Response.json({ enabled: false }));
  vi.stubGlobal("fetch", fetch);
  render(preference());
  const choice = screen.getByRole("switch");
  await waitFor(() => {
    expect(choice).toBeEnabled();
  });
  await user.click(choice);
  await screen.findByText("Could not save this choice.");
  expect(choice).toBeChecked();
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(choice).not.toBeChecked();
  });
  expect(
    fetch.mock.calls
      .slice(1)
      .map(
        (call) =>
          JSON.parse((call[1] as RequestInit).body as string) as unknown,
      ),
  ).toEqual([{ enabled: false }, { enabled: false }]);
});

it("does not read or save offline, and revalidates before allowing changes on reconnect", async () => {
  const pending = deferred();
  const fetch = vi.fn().mockReturnValue(pending.promise);
  vi.stubGlobal("fetch", fetch);
  const view = render(preference({ online: false }));
  expect(fetch).not.toHaveBeenCalled();
  expect(screen.getByRole("switch")).toBeDisabled();
  view.rerender(preference());
  expect(screen.getByRole("switch")).toBeDisabled();
  await act(async () => {
    pending.resolve(Response.json({ enabled: true }));
    await pending.promise;
  });
  expect(screen.getByRole("switch")).toBeChecked();
  view.rerender(preference({ online: false }));
  expect(screen.getByRole("switch")).toBeDisabled();
});

it("disables a stale value and ignores an older read after another device changes it", async () => {
  const old = deferred();
  const fresh = deferred();
  vi.stubGlobal(
    "fetch",
    vi.fn().mockReturnValueOnce(old.promise).mockReturnValueOnce(fresh.promise),
  );
  const view = render(preference());
  view.rerender(
    preference({
      events: [
        create(EventSchema, {
          cursor: 4n,
          kind: "settings_changed",
          text: "chats.auto_organize",
        }),
      ],
    }),
  );
  expect(screen.getByRole("switch")).toBeDisabled();
  await act(async () => {
    fresh.resolve(Response.json({ enabled: false }));
    await fresh.promise;
  });
  expect(screen.getByRole("switch")).not.toBeChecked();
  await act(async () => {
    old.resolve(Response.json({ enabled: true }));
    await old.promise;
  });
  expect(screen.getByRole("switch")).not.toBeChecked();
  expect(screen.getByRole("switch")).toBeEnabled();
});

it("keeps a known value disabled when a remote refresh fails until retry confirms it", async () => {
  const user = userEvent.setup();
  vi.stubGlobal(
    "fetch",
    vi
      .fn()
      .mockResolvedValueOnce(Response.json({ enabled: true }))
      .mockRejectedValueOnce(new Error("refresh"))
      .mockResolvedValueOnce(Response.json({ enabled: false })),
  );
  const view = render(preference());
  await waitFor(() => {
    expect(screen.getByRole("switch")).toBeEnabled();
  });
  view.rerender(
    preference({
      events: [
        create(EventSchema, {
          cursor: 5n,
          kind: "settings_changed",
          text: "chats.auto_organize",
        }),
      ],
    }),
  );
  await screen.findByText("Could not load the saved choice.");
  expect(screen.getByRole("switch")).toBeChecked();
  expect(screen.getByRole("switch")).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(screen.getByRole("switch")).toBeEnabled();
  });
  expect(screen.getByRole("switch")).not.toBeChecked();
});

it("does not apply an old account's pending save to a new account", async () => {
  const user = userEvent.setup();
  const oldSave = deferred();
  vi.stubGlobal(
    "fetch",
    vi
      .fn()
      .mockResolvedValueOnce(Response.json({ enabled: true }))
      .mockReturnValueOnce(oldSave.promise)
      .mockResolvedValueOnce(Response.json({ enabled: true })),
  );
  const view = render(preference());
  await waitFor(() => {
    expect(screen.getByRole("switch")).toBeEnabled();
  });
  await user.click(screen.getByRole("switch"));
  view.rerender(preference({ key: "second" }));
  await waitFor(() => {
    expect(screen.getByRole("switch")).toBeEnabled();
  });
  await act(async () => {
    oldSave.resolve(Response.json({ enabled: false }));
    await oldSave.promise;
  });
  expect(screen.getByRole("switch")).toBeChecked();
});

it("rejects malformed boolean replies instead of coercing them into a choice", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(() => Promise.resolve(Response.json({ enabled: "true" }))),
  );
  await expect(autoOrganize("key")).rejects.toThrow("invalid");
  await expect(securityNotifications("key")).rejects.toThrow("invalid");
});

it("keeps a confirmed opt-in migration when an older category read arrives afterward", async () => {
  const pending = deferred();
  vi.stubGlobal(
    "fetch",
    vi.fn((_path: string, init: RequestInit) =>
      init.method === "GET"
        ? pending.promise
        : Promise.resolve(
            Response.json({
              important: true,
              replies: true,
              scheduled: true,
              phone_after: 3,
              chats: {},
            }),
          ),
    ),
  );
  render(<NotificationCategories engineKey="key" />);
  await act(async () => {
    await alertPreferences("key", { legacy: true });
  });
  expect(screen.getByRole("switch", { name: "Replies" })).toBeChecked();
  await act(async () => {
    pending.resolve(
      Response.json({
        important: true,
        replies: false,
        scheduled: false,
        phone_after: 3,
        chats: {},
      }),
    );
    await pending.promise;
  });
  expect(screen.getByRole("switch", { name: "Replies" })).toBeChecked();
  expect(
    screen.getByRole("switch", { name: "Scheduled replies" }),
  ).toBeChecked();
});

it("does not let an older opt-in response replace a later category change", async () => {
  const pending = deferred();
  vi.stubGlobal(
    "fetch",
    vi.fn((_path: string, init: RequestInit) => {
      const change =
        typeof init.body === "string"
          ? (JSON.parse(init.body) as Record<string, unknown>)
          : null;
      return change?.["legacy"] === true
        ? pending.promise
        : Promise.resolve(
            Response.json({
              important: true,
              replies: false,
              scheduled: false,
              phone_after: 3,
              chats: {},
            }),
          );
    }),
  );
  render(<NotificationCategories engineKey="key" />);
  await waitFor(() => {
    expect(screen.getByRole("switch", { name: "Replies" })).toBeEnabled();
  });
  const migration = alertPreferences("key", { legacy: true });
  await act(async () => {
    await alertPreferences("key", { replies: false });
  });
  await act(async () => {
    pending.resolve(
      Response.json({
        important: true,
        replies: true,
        scheduled: true,
        phone_after: 3,
        chats: {},
      }),
    );
    await migration;
  });
  expect(screen.getByRole("switch", { name: "Replies" })).not.toBeChecked();
});

it("keeps security and category preferences independent of a denied device and previews locally", async () => {
  const user = userEvent.setup();
  const choose = vi.fn();
  const notifications: Notifications = {
    platform: "web",
    gateway: null,
    on: false,
    switching: null,
    problem: "denied",
    banner: null,
    online: true,
    choose,
    refresh: vi.fn(),
    dismiss: vi.fn(),
    hold: vi.fn(),
  };
  const fetch = vi.fn((path: string, init: RequestInit) =>
    Promise.resolve(
      Response.json(
        path === "/api/notifications/security"
          ? { enabled: init.method === "POST" }
          : {
              important: true,
              replies: true,
              scheduled: false,
              phone_after: 3,
              chats: {},
            },
      ),
    ),
  );
  vi.stubGlobal("fetch", fetch);
  render(
    <NotificationsPage
      notifications={notifications}
      engineKey="key"
      online
      events={[]}
    />,
  );
  const security = screen.getByRole("switch", {
    name: "Security · key-read alerts",
  });
  await waitFor(() => {
    expect(security).toBeEnabled();
  });
  expect(security).not.toBeChecked();
  expect(await screen.findByRole("switch", { name: "Replies" })).toBeEnabled();
  await user.click(security);
  await waitFor(() => {
    expect(security).toBeChecked();
  });
  expect(choose).not.toHaveBeenCalled();
  const callsBeforePreview = fetch.mock.calls.length;
  await user.click(
    screen.getByRole("button", { name: "Notification preview" }),
  );
  expect(
    screen.getByText("This is a local preview, not a delivered notification."),
  ).toBeVisible();
  expect(
    screen.getByText(
      "Allow notifications for this site in your browser settings.",
    ),
  ).toBeVisible();
  expect(fetch).toHaveBeenCalledTimes(callsBeforePreview);
  expect(choose).not.toHaveBeenCalled();
});
