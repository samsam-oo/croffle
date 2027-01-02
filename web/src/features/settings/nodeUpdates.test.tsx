import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { findPage, InSettings } from "../../test/settings";
import type { NodeInfo } from "../connection";
import { changed } from "../connection/changes";
import type { NodesEngine } from "./nodeEntries";
import { NodesPage } from "./NodesPage";

const KEY = "fake-device-key-for-tests-only";
const COMMAND = "cargo install --path node --locked --force --bin croffle";

/** What the engine tells of a node that runs 1.0.5 as a service. */
const CURRENT = {
  version: "1.0.5",
  platform: "linux-x86_64",
  daemon: true,
  can_update: true,
  busy: false,
  state: "idle",
  target: "",
  error: "",
  online: true,
  supported: true,
  latest_version: "1.0.6",
  available: true,
  release_error: "",
  manual_command: COMMAND,
  verification: "github_https_sha256_no_signature",
};
type Status = typeof CURRENT;

/** The engine's part: what it tells now, and what was asked of it. */
let status: Status | null;
let starts: unknown[];
let answerStart: () => Response;

const json = (code: number, body: unknown) =>
  new Response(JSON.stringify(body), {
    status: code,
    headers: { "Content-Type": "application/json" },
  });

beforeEach(() => {
  window.history.replaceState(null, "", "/settings/nodes");
  status = CURRENT;
  starts = [];
  answerStart = () => {
    status = { ...CURRENT, available: false, state: "downloading" };
    return json(202, status);
  };
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => {
      if (path !== "/api/nodes/3/update") {
        return Promise.resolve(json(404, { error: "not_found" }));
      }
      if (init.method === "POST") {
        starts.push(JSON.parse(init.body as string));
        return Promise.resolve(answerStart());
      }
      return Promise.resolve(
        status === null ? json(403, { error: "forbidden" }) : json(200, status),
      );
    }),
  );
});

const studio: NodeInfo = { id: 3, scopes: 7, online: true, name: "Studio" };

function renderNodes({ linked = false } = {}) {
  const engine: NodesEngine = {
    status: "online",
    error: null,
    key: KEY,
    nodes: [studio],
    devices: [1, 3].map((id) => ({
      id,
      kind: id === 3 ? "node" : "device",
      paired_at: 0,
      last_ip: null,
      client: id === 3 ? null : "Safari on macOS",
      last_connected_at: null,
      ...(linked && id === 3 ? { linked_device_id: 1 } : {}),
    })),
    grant: vi.fn(),
    revoke: vi.fn(),
  };
  return render(
    <InSettings>
      <NodesPage engine={engine} bots={[]} currentId={1} />
    </InSettings>,
  );
}

const row = () => screen.getByRole("group", { name: "Studio" });
const button = (name: string) => screen.findByRole("button", { name });
const UPDATE = "Update Studio";

/** The engine says that something about the updates is another now. */
async function report(next: Partial<Status>) {
  status = { ...CURRENT, ...next };
  await act(async () => {
    changed(KEY, [RpcMethod.NODE_UPDATE_STATUS]);
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
}

/** The second press; one right after the first is a double click. */
async function confirm(user: UserEvent, name: string) {
  await new Promise((resolve) => setTimeout(resolve, 300));
  await user.click(await button(name));
}

describe("the update of a node", () => {
  it("is offered in the list and on the page of the node, and starts at once", async () => {
    const user = userEvent.setup();
    renderNodes();
    expect(await button(UPDATE)).toBeEnabled();
    expect(row()).toHaveTextContent("Version 1.0.6 available");
    await user.click(screen.getByRole("button", { name: /^Studio/ }));
    const page = within(await findPage("Studio"));
    expect(page.getByText(/^It runs 1\.0\.5 now/)).toBeVisible();
    await user.click(page.getByRole("button", { name: UPDATE }));
    expect(starts).toEqual([{ version: "1.0.6", force: false }]);
    const running = await page.findByText("Updating…");
    expect(running).toBeVisible();
    // The pressed button is gone, and the focus is on what it did.
    expect(document.activeElement).toContainElement(running);
    expect(page.queryByRole("button", { name: UPDATE })).toBeNull();
  });

  it("tells what it stops while a bot uses the node, and starts on the second press", async () => {
    status = { ...CURRENT, busy: true };
    const user = userEvent.setup();
    renderNodes();
    await user.click(await button(UPDATE));
    expect(starts).toEqual([]);
    expect(row()).toHaveTextContent("A bot is using it now");
    expect(row()).toHaveTextContent("Updating stops the commands that run.");
    await confirm(user, `Confirm: ${UPDATE}`);
    expect(starts).toEqual([{ version: "1.0.6", force: true }]);
    expect(await screen.findByText("Updating…")).toBeVisible();
  });

  it("asks when a bot turned out to use the node, without trying again itself", async () => {
    const user = userEvent.setup();
    renderNodes();
    const start = await button(UPDATE);
    answerStart = () => {
      status = { ...CURRENT, busy: true };
      return json(409, { error: "conflict" });
    };
    await user.click(start);
    const ask = await button(`Confirm: ${UPDATE}`);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(starts).toHaveLength(1);
    answerStart = () => json(202, { ...CURRENT, state: "downloading" });
    // The rest of a double click on the first one.
    await user.click(ask);
    expect(starts).toHaveLength(1);
    await confirm(user, `Confirm: ${UPDATE}`);
    expect(starts[1]).toEqual({ version: "1.0.6", force: true });
  });

  it("asks anew when there is another version by now", async () => {
    status = { ...CURRENT, busy: true };
    const user = userEvent.setup();
    renderNodes();
    await user.click(await button(UPDATE));
    await report({ busy: true, latest_version: "1.0.7" });
    await confirm(user, UPDATE);
    expect(starts).toEqual([]);
    await confirm(user, `Confirm: ${UPDATE}`);
    expect(starts).toEqual([{ version: "1.0.7", force: true }]);
  });

  it("waits for one answer before it asks again, however much is new", async () => {
    renderNodes();
    await button(UPDATE);
    const answered = vi.mocked(fetch).getMockImplementation();
    const held: (() => void)[] = [];
    vi.mocked(fetch).mockImplementation(
      (...asked) =>
        new Promise((resolve, reject) => {
          held.push(() => {
            answered?.(...asked).then(resolve, reject);
          });
        }),
    );
    for (let count = 0; count < 20; count += 1) {
      await report({ latest_version: "1.0.7" });
    }
    expect(held).toHaveLength(1);
    await act(async () => {
      held[0]?.();
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    // What came meanwhile is asked for once.
    expect(held).toHaveLength(2);
    await act(async () => {
      held[1]?.();
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(row()).toHaveTextContent("Version 1.0.7 available");
  });

  it.each([
    [409, "Could not start the update. Try again."],
    [403, "Only owners and admins can update it."],
  ])("tells that it did not start after %i", async (code, text) => {
    const user = userEvent.setup();
    renderNodes();
    answerStart = () => json(code, { error: "conflict" });
    await user.click(await button(UPDATE));
    expect(await screen.findByRole("alert")).toHaveTextContent(text);
    expect(await button(UPDATE)).toBeEnabled();
    expect(starts).toHaveLength(1);
  });

  it("follows an update started anywhere to its end, also over the lost connection", async () => {
    renderNodes();
    await button(UPDATE);
    for (const step of [
      { state: "verifying" },
      { state: "restarting", online: false, supported: false },
    ]) {
      await report({ ...step, available: false });
      expect(row()).toHaveTextContent("Updating…");
    }
    await report({ state: "done", version: "1.0.6", available: false });
    expect(row()).toHaveTextContent("Up to date");
  });

  it("asks again by itself while it runs", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      status = { ...CURRENT, state: "restarting", available: false };
      renderNodes();
      expect(await screen.findByText("Updating…")).toBeVisible();
      status = {
        ...CURRENT,
        version: "1.0.6",
        state: "done",
        available: false,
      };
      await act(() => vi.advanceTimersByTimeAsync(3000));
      expect(await screen.findByText("Up to date")).toBeVisible();
      const asked = vi.mocked(fetch).mock.calls.length;
      await act(() => vi.advanceTimersByTimeAsync(10_000));
      expect(vi.mocked(fetch).mock.calls).toHaveLength(asked);
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps quiet about one that ended before the page opened", async () => {
    status = { ...CURRENT, version: "1.0.6", state: "done", available: false };
    const user = userEvent.setup();
    renderNodes();
    await user.click(screen.getByRole("button", { name: /^Studio/ }));
    const page = within(await findPage("Studio"));
    expect(await page.findByText("1.0.6")).toBeVisible();
    expect(page.queryByText("Up to date")).toBeNull();
  });

  it("tells what still runs after a failure, which can be tried again", async () => {
    status = { ...CURRENT, state: "failed", error: "rolled back" };
    const user = userEvent.setup();
    renderNodes();
    await user.click(await button("Try again to update Studio"));
    expect(starts).toEqual([{ version: "1.0.6", force: false }]);

    // Nobody knows how this one ended: nothing is claimed of it.
    await report({
      state: "failed",
      available: false,
      online: false,
      supported: false,
    });
    await user.click(screen.getByRole("button", { name: /^Studio/ }));
    const page = within(await findPage("Studio"));
    expect(
      page.getByText("How it ended is not known. Check that computer."),
    ).toBeVisible();
    expect(page.queryByText(/still runs/)).toBeNull();
    expect(page.queryByRole("button", { name: /update Studio/i })).toBeNull();
  });

  it("gives the command for a node that was started by hand", async () => {
    status = {
      ...CURRENT,
      daemon: false,
      can_update: false,
      available: false,
    };
    const user = userEvent.setup();
    renderNodes();
    await user.click(await button("Copy command to update Studio"));
    await expect(navigator.clipboard.readText()).resolves.toBe(COMMAND);
    expect(row()).toHaveTextContent("Version 1.0.6 available");
    expect(starts).toEqual([]);
  });

  it.each<[string, Partial<Status> | null, boolean]>([
    [
      "that is up to date",
      { latest_version: "1.0.5", available: false },
      false,
    ],
    [
      "that is newer than the release",
      {
        version: "1.0.10",
        latest_version: "1.0.9",
        daemon: false,
        can_update: false,
        available: false,
      },
      false,
    ],
    [
      "that a desktop app runs, which updates with the app",
      { daemon: false, can_update: false, available: false },
      true,
    ],
    ["whose release has no file for it", { available: false }, false],
    ["of someone who may not update it", null, false],
  ])("offers nothing for a node %s", async (_, fields, linked) => {
    status = fields === null ? null : { ...CURRENT, ...fields };
    renderNodes({ linked });
    await waitFor(() => {
      expect(fetch).toHaveBeenCalled();
    });
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(row()).not.toHaveTextContent(/version|update/i);
  });
});
