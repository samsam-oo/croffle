import { invoke } from "@tauri-apps/api/core";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { findPage, InSettings, pageBack, queryPage } from "../../test/settings";
import type { Bot, Device, NodeInfo } from "../connection";
import { MESSAGES } from "../connection/client";
import type { Computer } from "../shell/computer";
import { DeviceNodes } from "./DeviceNodes";
import type { NodesEngine } from "./nodeEntries";
import { NodesPage as Page } from "./NodesPage";

vi.mock(import("@tauri-apps/api/core"), async (importOriginal) => ({
  ...(await importOriginal()),
  invoke: vi.fn(),
}));

const BOTS: readonly Bot[] = [
  { id: 1, name: "Juniper", sessionId: 1n },
  { id: 2, name: "Maple", sessionId: 2n },
  { id: 3, name: "Atlas", sessionId: 3n },
];

function NodesPage({ engine }: { readonly engine: NodesEngine }) {
  return (
    <InSettings>
      <Page engine={engine} bots={BOTS} currentId={BROWSER.id} />
    </InSettings>
  );
}

const LIST = "/settings/nodes";
const PAIRED = Date.UTC(2026, 11, 1, 9, 30);
const CONNECTED = Date.UTC(2026, 11, 19, 14, 5);
const WITHDRAW = "Withdraw all permissions";

function device(fields: Partial<Device> & Pick<Device, "id">): Device {
  return {
    kind: "node",
    paired_at: PAIRED,
    last_ip: null,
    client: null,
    last_connected_at: null,
    ...fields,
  };
}

/** The browser in use, which every loaded device list holds. */
const BROWSER = device({ id: 1, kind: "device", client: "Chrome on macOS" });

/** An engine whose device list holds this browser and every node. */
function fakeEngine(
  nodes: readonly NodeInfo[],
  overrides: Partial<NodesEngine> = {},
): NodesEngine {
  return {
    status: "online",
    error: null,
    key: "fake-device-key-for-tests-only",
    nodes,
    devices: [BROWSER, ...nodes.map(({ id }) => device({ id }))],
    grant: vi.fn(() => Promise.resolve(true)),
    revoke: vi.fn(),
    ...overrides,
  };
}

beforeEach(() => {
  window.history.replaceState(null, "", LIST);
});

/** A node's row, also behind a page. */
function row(name: string): HTMLElement {
  return screen.getByRole("group", { name, hidden: true });
}

/** The button of a row that opens the page of its node. */
function opener(name: string): HTMLElement {
  const [button] = within(row(name)).getAllByRole("button", { hidden: true });
  if (button === undefined) throw new Error(`No way to ${name}`);
  return button;
}

async function openPage(user: UserEvent, name: string): Promise<HTMLElement> {
  await user.click(opener(name));
  return findPage(name);
}

/** Waits until the list is back; the step back in the history ends later. */
async function listShown(): Promise<void> {
  await waitFor(() => {
    expect(
      document.querySelector('[data-slot="settings-detail-page"]'),
    ).toBeNull();
    expect(window.location.pathname).toBe(LIST);
  });
}

/** Presses the button that asks for a second press once more. */
async function confirmed(user: UserEvent, action: string): Promise<void> {
  // A press right after the first one is a double click.
  await new Promise((resolve) => setTimeout(resolve, 300));
  await user.click(screen.getByRole("button", { name: `Confirm: ${action}` }));
}

/** A phone-sized viewport: no `min-width` query matches. */
function onPhone(): void {
  vi.stubGlobal("matchMedia", (media: string) => ({
    matches: false,
    media,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
}

/** The node, scopes, and bots, if any, of the last grant asked for. */
function lastGrant(engine: NodesEngine) {
  return vi.mocked(engine.grant).mock.lastCall?.slice(0, 3);
}

/** What the switches of `page` allow. */
function allowed(page: HTMLElement): string[] {
  return within(page)
    .getAllByRole("switch")
    .filter((control) => control.getAttribute("aria-checked") === "true")
    .map((control) => control.getAttribute("aria-label") ?? "");
}

const studio = {
  id: 3,
  scopes: 7,
  bot_ids: null,
  online: true,
  name: "Studio",
} satisfies NodeInfo;
const attic = { ...studio, id: 4, name: "Attic" } satisfies NodeInfo;

describe("the list of nodes", () => {
  it.each<[string, Partial<NodeInfo>]>([
    ["Studio Online · All bots use it", {}],
    ["Studio Offline · 2 bots use it", { online: false, bot_ids: [1, 2] }],
    ["Studio Online · No bots use it", { bot_ids: [] }],
    [
      "Studio Online · All bots use it Not available: MCP",
      { scopes: 16, effective: 0 },
    ],
  ])("sums a node up as %s", (name, fields) => {
    render(<NodesPage engine={fakeEngine([{ ...studio, ...fields }])} />);
    expect(opener("Studio")).toHaveAccessibleName(name);
  });

  it("keeps nodes that wait apart, and approves the right one of equal names", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([
      { ...studio, id: 2 },
      { id: 3, scopes: 7, online: true, hostname: "studio.example" },
      { ...studio, id: 9, scopes: 0 },
    ]);
    render(<NodesPage engine={engine} />);
    const listed = (name: string) =>
      within(screen.getByRole("list", { name }))
        .getAllByRole("group")
        .map((group) => group.getAttribute("aria-label"));
    // Numbered in the engine's order, so approving one renames neither.
    expect(listed("Connected computers")).toEqual([
      "Studio (1)",
      "studio.example",
    ]);
    expect(listed("Computers waiting for approval")).toEqual(["Studio (2)"]);
    expect(row("Studio (2)")).toHaveTextContent("Asked to connect");

    const page = within(await openPage(user, "Studio (2)"));
    expect(engine.grant).not.toHaveBeenCalled();
    await user.click(page.getByRole("button", { name: "Approve node" }));
    expect(lastGrant(engine)).toEqual([9, 7, undefined]);
  });

  it("tells a loading list, an empty one, and a failure apart", () => {
    const { rerender } = render(
      <NodesPage engine={fakeEngine([], { devices: [] })} />,
    );
    expect(screen.getByText("The node list is loading.")).toBeVisible();

    // The device list already names a node this list still lacks.
    rerender(
      <NodesPage
        engine={fakeEngine([], { devices: [BROWSER, device({ id: 3 })] })}
      />,
    );
    expect(screen.getByText("The node list is loading.")).toBeVisible();

    rerender(<NodesPage engine={fakeEngine([])} />);
    expect(screen.getByText("No nodes yet")).toBeVisible();
    expect(screen.getByRole("button", { name: "Add node" })).toBeEnabled();

    rerender(
      <NodesPage engine={fakeEngine([], { error: MESSAGES.forbidden })} />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.forbidden);
  });

  it("never shows a node's ID, also without a name", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine(
      [
        { id: 90817, scopes: 7, online: true },
        { id: 90818, scopes: 0, online: true },
      ],
      { renameNode: vi.fn(() => Promise.resolve(true)) },
    );
    render(<NodesPage engine={engine} />);
    const page = within(await openPage(user, "Unnamed node (1)"));
    await user.click(page.getByRole("button", { name: "Rename" }));
    expect(page.getByRole("textbox", { name: "Node name" })).toHaveFocus();
    // Neither in the text nor in a label or placeholder.
    expect(document.body.innerHTML).not.toMatch(/9081[78]/);
  });
});

describe("what bots may do with a node", () => {
  it("approves a node that waits with what was chosen", async () => {
    const user = userEvent.setup();
    const pending = { ...studio, scopes: 0 };
    const engine = fakeEngine([pending]);
    const { rerender } = render(<NodesPage engine={engine} />);
    const page = await openPage(user, "Studio");
    expect(allowed(page)).toEqual(["Shell", "Files", "Screen"]);
    await user.click(within(page).getByRole("switch", { name: "Files" }));
    const approve = { name: "Approve node" };
    await user.click(within(page).getByRole("button", approve));
    expect(engine.grant).toHaveBeenCalledTimes(1);
    expect(lastGrant(engine)).toEqual([3, 5, undefined]);
    // Not applied locally: it waits until the engine reports it.
    expect(within(page).getByRole("button", approve)).toBeVisible();

    rerender(
      <NodesPage engine={{ ...engine, nodes: [{ ...pending, scopes: 5 }] }} />,
    );
    expect(within(page).queryByRole("button", approve)).toBeNull();
    expect(allowed(page)).toEqual(["Shell", "Screen"]);
    expect(within(page).getByText("Node saved.")).toBeInTheDocument();
    // The pressed button is gone, and the focus stays on the page.
    expect(page).toContainElement(document.activeElement as HTMLElement);
    expect(row("Studio")).toHaveTextContent("All bots use it");
  });

  it.each([
    ["a current engine", { effective: 0, supported: 31 }, 31],
    ["an engine from before MCP", { effective: 0 }, 15],
    ["an engine from before Browser", {}, 7],
  ])("starts an approval with all that %s can grant", async (_, told, all) => {
    const user = userEvent.setup();
    const engine = fakeEngine([{ id: 7, scopes: 0, online: true, ...told }]);
    render(<NodesPage engine={engine} />);
    const page = await openPage(user, "Unnamed node");
    expect(allowed(page)).toEqual(
      ["Shell", "Files", "Screen", "Browser", "MCP"].filter(
        (_scope, bit) => (all & (1 << bit)) !== 0,
      ),
    );
    await user.click(
      within(page).getByRole("button", { name: "Approve node" }),
    );
    expect(lastGrant(engine)).toEqual([7, all, undefined]);
  });

  it("offers Save only for a change, and never without any permission", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([
      { ...studio, scopes: 17, effective: 17, supported: 31 },
    ]);
    render(<NodesPage engine={engine} />);
    const page = await openPage(user, "Studio");
    const scope = (name: string) => within(page).getByRole("switch", { name });
    const save = () => within(page).queryByRole("button", { name: "Save" });
    expect(allowed(page)).toEqual(["Shell", "MCP"]);
    expect(save()).toBeNull();
    await user.click(scope("Shell"));
    await user.click(scope("MCP"));
    expect(save()).toBeDisabled();
    expect(
      within(page).getByText("Select at least one permission."),
    ).toBeVisible();
    await user.click(scope("Browser"));
    await user.click(within(page).getByRole("button", { name: "Save" }));
    expect(lastGrant(engine)).toEqual([3, 8, undefined]);
    await user.click(
      within(page).getByRole("button", { name: "Undo changes" }),
    );
    expect(allowed(page)).toEqual(["Shell", "MCP"]);
    expect(save()).toBeNull();
  });

  it("keeps a choice over a refresh, but not over a change elsewhere", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([studio]);
    const { rerender } = render(<NodesPage engine={engine} />);
    const page = await openPage(user, "Studio");
    await user.click(within(page).getByRole("switch", { name: "Files" }));
    rerender(
      <NodesPage
        engine={{ ...engine, nodes: [{ ...studio, online: false }] }}
      />,
    );
    expect(allowed(page)).toEqual(["Shell", "Screen"]);
    rerender(
      <NodesPage engine={{ ...engine, nodes: [{ ...studio, scopes: 4 }] }} />,
    );
    expect(allowed(page)).toEqual(["Screen"]);
    expect(within(page).queryByRole("button", { name: "Save" })).toBeNull();
    expect(engine.grant).not.toHaveBeenCalled();
  });

  it("chooses the bots on a page of their own and sends only what changed", async () => {
    const user = userEvent.setup();
    // The roster does not hold bot 9 yet.
    const engine = fakeEngine([{ ...studio, bot_ids: [2, 9] }]);
    render(<NodesPage engine={engine} />);
    const page = within(await openPage(user, "Studio"));
    await user.click(page.getByRole("button", { name: /^2 bots ?Maple$/ }));
    const inner = within(await findPage("Bots that may use it"));
    const box = (name: string) => inner.getByRole("checkbox", { name });
    expect(box("All")).not.toBeChecked();
    expect(box("Maple")).toBeChecked();
    await user.click(box("Atlas"));
    await user.click(inner.getByRole("button", { name: "Save" }));
    expect(lastGrant(engine)).toEqual([3, 7, [2, 3, 9]]);

    await user.click(box("All"));
    for (const { name } of BOTS) expect(box(name)).toBeChecked();
    await user.click(pageBack());
    await waitFor(() => {
      expect(screen.queryByRole("checkbox")).toBeNull();
    });
    // The choice went back with them, and nothing was asked or saved.
    expect(
      page.getByRole("button", { name: /^All bots ?Also bots/ }),
    ).toHaveFocus();
    await user.click(page.getByRole("switch", { name: "Files" }));
    await user.click(page.getByRole("button", { name: "Save" }));
    expect(lastGrant(engine)).toEqual([3, 5, null]);
  });

  it("offers no bots on an engine that does not tell them", async () => {
    const user = userEvent.setup();
    render(
      <NodesPage
        engine={fakeEngine([
          { id: 3, scopes: 7, online: true, name: "Studio" },
        ])}
      />,
    );
    const page = within(await openPage(user, "Studio"));
    expect(page.getByRole("switch", { name: "Shell" })).toBeChecked();
    expect(page.queryByText("Bots that may use it")).toBeNull();
  });

  it("sends one save at a time and keeps the choice when it fails", async () => {
    const user = userEvent.setup();
    let answer: (saved: boolean) => void = () => undefined;
    const grant = vi.fn<NodesEngine["grant"]>(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );
    const engine = fakeEngine([studio], { grant });
    render(<NodesPage engine={engine} />);
    const page = within(await openPage(user, "Studio"));
    const files = page.getByRole("switch", { name: "Files" });
    const save = () => page.getByRole("button", { name: "Save" });
    await user.click(files);
    await user.click(save());
    await user.click(save());
    expect(grant).toHaveBeenCalledTimes(1);
    expect(files).toBeDisabled();
    await act(async () => {
      // It is seen here, so the engine need not show it.
      expect(grant.mock.lastCall?.[3]?.(MESSAGES.requestFailed)).toBe(true);
      answer(false);
      await Promise.resolve();
    });
    expect(page.getByRole("alert")).toHaveTextContent(MESSAGES.requestFailed);
    expect(files).toBeEnabled();
    expect(files).not.toBeChecked();
    expect(save()).toHaveFocus();

    // Leaving while it is being saved loses nothing and asks nothing. What
    // goes wrong then is for the list to tell.
    await user.click(save());
    expect(page.queryByRole("alert")).toBeNull();
    await user.click(pageBack());
    await listShown();
    expect(grant.mock.lastCall?.[3]?.(MESSAGES.requestFailed)).toBe(false);
  });

  it.each(["a wide window", "a phone"])(
    "asks before a choice is lost on %s",
    async (on) => {
      if (on === "a phone") onPhone();
      const user = userEvent.setup();
      const engine = fakeEngine([studio]);
      render(<NodesPage engine={engine} />);
      const page = await openPage(user, "Studio");
      await user.click(within(page).getByRole("switch", { name: "Files" }));
      await user.keyboard("{Escape}");
      await user.click(screen.getByRole("button", { name: "Keep editing" }));
      expect(allowed(page)).toEqual(["Shell", "Screen"]);
      await user.click(pageBack());
      await user.click(screen.getByRole("button", { name: "Discard" }));
      await listShown();
      await waitFor(() => {
        expect(opener("Studio")).toHaveFocus();
      });
      expect(allowed(await openPage(user, "Studio"))).toEqual([
        "Shell",
        "Files",
        "Screen",
      ]);
      expect(engine.grant).not.toHaveBeenCalled();
    },
  );

  it("tells what the node does not offer of what it may do", async () => {
    const user = userEvent.setup();
    const node = { ...studio, scopes: 17, effective: 1, supported: 31 };
    const engine = fakeEngine([node]);
    const { rerender } = render(<NodesPage engine={engine} />);
    const hint = /not offering MCP/;
    // The list keeps to the short form.
    expect(row("Studio")).toHaveTextContent("Not available: MCP");
    expect(screen.queryByText(hint)).toBeNull();
    await openPage(user, "Studio");
    expect(screen.getByText(hint)).toBeVisible();
    for (const change of [
      { effective: 17 },
      { effective: 0, online: false },
      { scopes: 1 },
    ]) {
      rerender(
        <NodesPage engine={{ ...engine, nodes: [{ ...node, ...change }] }} />,
      );
      expect(screen.queryByText(hint)).toBeNull();
      expect(row("Studio")).not.toHaveTextContent("Not available");
    }
  });

  it("stays readable but unchangeable while offline", async () => {
    const user = userEvent.setup();
    render(
      <NodesPage
        engine={fakeEngine([studio, { ...attic, scopes: 0 }], {
          status: "offline",
          error: MESSAGES.unreachable,
          renameNode: vi.fn(() => Promise.resolve(true)),
        })}
      />,
    );
    expect(screen.getByRole("button", { name: "Add node" })).toBeDisabled();
    // The lost connection has its own notice; it is no failure of this page.
    expect(screen.queryByRole("alert")).toBeNull();
    for (const [name, buttons] of [
      ["Studio", ["Rename", WITHDRAW, "Revoke"]],
      ["Attic", ["Rename", "Revoke", "Approve node"]],
    ] as const) {
      const page = within(await openPage(user, name));
      for (const control of page.getAllByRole("switch")) {
        expect(control).toBeDisabled();
      }
      for (const button of buttons) {
        expect(page.getByRole("button", { name: button })).toBeDisabled();
      }
      // Its last known state may be stale by now, so it is not repeated.
      expect(page.queryByText("Online")).toBeNull();
      expect(page.getByText("Unknown")).toBeVisible();
      await user.click(pageBack());
      await listShown();
    }
  });
});

describe("taking a node away", () => {
  it("withdraws on the second press and keeps the bots for the next approval", async () => {
    const user = userEvent.setup();
    const limited = { ...studio, bot_ids: [2] };
    const engine = fakeEngine([limited]);
    const { rerender } = render(<NodesPage engine={engine} />);
    const page = await openPage(user, "Studio");
    await user.click(within(page).getByRole("button", { name: WITHDRAW }));
    expect(engine.grant).not.toHaveBeenCalled();
    await confirmed(user, WITHDRAW);
    expect(lastGrant(engine)).toEqual([3, 0, undefined]);

    rerender(
      <NodesPage engine={{ ...engine, nodes: [{ ...limited, scopes: 0 }] }} />,
    );
    // The page stays, with nothing left on it to withdraw.
    expect(within(page).queryByRole("button", { name: WITHDRAW })).toBeNull();
    expect(page).toContainElement(document.activeElement as HTMLElement);
    await user.click(
      within(page).getByRole("button", { name: "Approve node" }),
    );
    expect(lastGrant(engine)).toEqual([3, 7, undefined]);
  });

  it("revokes on the second press and keeps the focus in the list", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([studio, attic]);
    const { rerender } = render(<NodesPage engine={engine} />);
    const page = await openPage(user, "Attic");
    await user.click(within(page).getByRole("button", { name: "Revoke" }));
    expect(engine.revoke).not.toHaveBeenCalled();
    await confirmed(user, "Revoke");
    expect(engine.revoke).toHaveBeenCalledExactlyOnceWith(4);

    // A refusal shows where it was asked for.
    rerender(
      <NodesPage engine={{ ...engine, error: MESSAGES.requestFailed }} />,
    );
    expect(within(page).getByRole("alert")).toHaveTextContent(
      MESSAGES.requestFailed,
    );

    rerender(
      <NodesPage
        engine={{
          ...engine,
          nodes: [studio],
          devices: engine.devices.filter(({ id }) => id !== 4),
        }}
      />,
    );
    await listShown();
    await waitFor(() => {
      expect(document.body).not.toHaveFocus();
      expect(document.activeElement).toContainElement(
        screen.getByRole("list", { name: "Connected computers" }),
      );
    });
  });
});

describe("the name and the facts of a node", () => {
  const nameField = () => screen.getByRole("textbox", { name: "Node name" });

  it("renames in place: Escape keeps the old name, Enter saves", async () => {
    const user = userEvent.setup();
    const renameNode = vi.fn(() => Promise.resolve(true));
    render(<NodesPage engine={fakeEngine([studio], { renameNode })} />);
    const page = within(await openPage(user, "Studio"));
    const rename = () => page.getByRole("button", { name: "Rename" });
    await user.click(rename());
    expect(nameField()).toHaveValue("Studio");
    await user.type(nameField(), "{End} two{Escape}");
    // The page itself closes with the next one only.
    expect(rename()).toHaveFocus();
    expect(renameNode).not.toHaveBeenCalled();

    await user.click(rename());
    await user.type(nameField(), "{End} two{Enter}");
    expect(renameNode).toHaveBeenCalledExactlyOnceWith(
      3,
      "Studio two",
      expect.any(Function),
    );
    await waitFor(() => {
      expect(rename()).toHaveFocus();
    });
  });

  it("keeps a refused name with its reason, and saves one on the way out", async () => {
    const user = userEvent.setup();
    let answer: (saved: boolean) => void = () => undefined;
    const renameNode = vi.fn<NonNullable<NodesEngine["renameNode"]>>(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );
    render(<NodesPage engine={fakeEngine([studio], { renameNode })} />);
    const page = within(await openPage(user, "Studio"));
    await user.click(page.getByRole("button", { name: "Rename" }));
    await user.type(nameField(), "{End} two{Enter}");
    await act(async () => {
      expect(renameNode.mock.lastCall?.[2]?.(MESSAGES.requestFailed)).toBe(
        true,
      );
      answer(false);
      await Promise.resolve();
    });
    expect(nameField()).toHaveValue("Studio two");
    expect(page.getByRole("alert")).toHaveTextContent(MESSAGES.requestFailed);

    await user.type(nameField(), " more");
    await user.click(pageBack());
    await listShown();
    expect(renameNode).toHaveBeenCalledTimes(2);
    // Nobody sees it here any more, so the engine shows it.
    expect(renameNode.mock.lastCall?.[2]?.(MESSAGES.requestFailed)).toBe(false);
  });

  it("tells where and when the computer was last seen", async () => {
    const user = userEvent.setup();
    render(
      <NodesPage
        engine={fakeEngine(
          [
            { id: 4, scopes: 7, online: true, hostname: "studio.example" },
            { id: 5, scopes: 7, online: false },
          ],
          {
            devices: [
              BROWSER,
              device({
                id: 4,
                last_ip: "192.0.2.4",
                last_connected_at: CONNECTED,
              }),
              device({ id: 5, last_ip: "192.0.2.5" }),
            ],
          },
        )}
      />,
    );
    expect(screen.queryByText("192.0.2.4")).toBeNull();
    const seen = await openPage(user, "studio.example");
    expect(within(seen).getByText("Online")).toBeVisible();
    expect(within(seen).getByText("192.0.2.4")).toBeVisible();
    for (const time of [CONNECTED, PAIRED]) {
      expect(
        seen.querySelector(`time[datetime="${new Date(time).toISOString()}"]`),
      ).toBeInTheDocument();
    }
    await user.click(pageBack());
    await listShown();
    // Never connected: the address is where it paired from.
    const quiet = within(await openPage(user, "Unnamed node"));
    expect(quiet.getByText("Paired from")).toBeVisible();
    expect(quiet.getByText("No connection recorded")).toBeVisible();
  });
});

describe("links to a node", () => {
  it.each([
    ["/settings/nodes/3", 7],
    ["/settings/nodes/3", 0],
    // The former addresses of its access lead to the same page.
    ["/settings/nodes/3/scopes", 7],
    ["/settings/nodes/3/scopes", 0],
  ])("opens %s of a node with the scopes %i", async (path, scopes) => {
    window.history.replaceState(null, "", path);
    const user = userEvent.setup();
    const engine = fakeEngine([{ ...studio, scopes }, attic]);
    render(<NodesPage engine={engine} />);
    expect(await findPage("Studio")).toBeVisible();
    expect(window.location.pathname).toBe(path);
    expect(engine.grant).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    await listShown();
    await waitFor(() => {
      expect(opener("Studio")).toHaveFocus();
    });
  });

  it("goes back and forth on a phone", async () => {
    onPhone();
    const user = userEvent.setup();
    render(<NodesPage engine={fakeEngine([studio, attic])} />);
    await openPage(user, "Studio");
    expect(window.location.pathname).toBe("/settings/nodes/3");
    window.history.back();
    await listShown();
    window.history.forward();
    expect(await findPage("Studio")).toBeVisible();
  });

  it("leaves the address of a node only once both lists lack it", async () => {
    window.history.replaceState(null, "", "/settings/nodes/3");
    const { rerender } = render(
      <NodesPage engine={fakeEngine([], { devices: [] })} />,
    );
    rerender(
      <NodesPage
        engine={fakeEngine([], { devices: [BROWSER, device({ id: 3 })] })}
      />,
    );
    rerender(<NodesPage engine={fakeEngine([attic], { status: "offline" })} />);
    expect(window.location.pathname).toBe("/settings/nodes/3");
    rerender(<NodesPage engine={fakeEngine([attic])} />);
    await listShown();
  });
});

describe("a node linked with the device that set it up", () => {
  const mac = device({ id: 5, kind: "device", client: "Safari on macOS" });
  const studio = {
    id: 3,
    scopes: 3,
    effective: 0,
    online: false,
    name: "Studio",
  };
  const linked = (node: NodeInfo, owner = mac.id) =>
    fakeEngine([node, { ...node, id: 4, name: "Attic" }], {
      devices: [
        BROWSER,
        mac,
        device({ id: 3, name: "Studio", linked_device_id: owner }),
        device({ id: 4, name: "Attic" }),
      ],
    });

  it("is an ordinary node outside the desktop app", async () => {
    const user = userEvent.setup();
    render(<NodesPage engine={linked(studio, BROWSER.id)} />);
    expect(screen.queryByRole("region", { name: "This computer" })).toBeNull();
    const page = await openPage(user, "Studio");
    expect(allowed(page)).toEqual(["Shell", "Files"]);
  });

  describe("in the desktop app on the linked computer", () => {
    const root = document.documentElement;
    const stopped: Computer = {
      origin: "https://engine.example.com",
      state: "stopped",
      home_available: true,
      needs_review: false,
      can_apply: true,
      bots: BOTS,
      bot_ids: null,
      scopes: 2,
      granted_scopes: studio.scopes,
      effective_scopes: null,
      node_id: studio.id,
      problem: null,
    };
    const run = vi.fn<(command: string, args: unknown) => Promise<void>>();
    let snapshot: Computer;

    beforeEach(() => {
      root.dataset["croffleDesktop"] = "true";
      root.dataset["croffleNode"] = stopped.state;
      snapshot = stopped;
      run.mockReset().mockResolvedValue(undefined);
      vi.mocked(invoke)
        .mockReset()
        .mockImplementation((command, args) =>
          command === "computer_info"
            ? Promise.resolve(snapshot)
            : run(command, args),
        );
    });

    afterEach(() => {
      root.removeAttribute("data-croffle-desktop");
      root.removeAttribute("data-croffle-node");
    });

    function computer() {
      return within(screen.getByRole("region", { name: "This computer" }));
    }

    it("edits the shared permissions and bots once, through the app", async () => {
      const user = userEvent.setup();
      const engine = linked({ ...studio, bot_ids: null }, BROWSER.id);
      render(<NodesPage engine={engine} />);
      const local = computer();
      expect(
        await local.findByRole("button", { name: "Start node" }),
      ).toBeEnabled();
      expect(screen.getByText("Studio")).toBe(local.getByText("Studio"));
      expect(local.getByText("Approved")).toBeVisible();
      expect(local.queryByText("Server access")).not.toBeInTheDocument();
      const saved = local.getByRole("group", { name: "Saved access" });
      const off = local.getByRole("group", { name: "Off on this computer" });
      expect(local.getByText("Files")).toBe(within(saved).getByText("Files"));
      expect(local.getByText("Shell")).toBe(within(off).getByText("Shell"));
      expect(local.getByText(/All bots/u)).toBeVisible();

      const change = local.getByRole("button", { name: /access|review/iu });
      expect(change).toHaveAccessibleName("Change access");
      await user.click(change);
      expect(queryPage("Studio")).toBeNull();
      expect(window.location.pathname).toBe(`${LIST}/3/scopes`);
      // Only the server allows Shell. It isn't already shared.
      const shell = local.getByRole("checkbox", { name: "Shell" });
      expect(shell).not.toBeChecked();
      expect(local.getByRole("checkbox", { name: "Files" })).toBeChecked();
      await user.click(shell);
      await user.click(local.getByRole("checkbox", { name: "Juniper" }));
      expect(run).not.toHaveBeenCalled();
      snapshot = { ...stopped, scopes: 3, bot_ids: [2, 3] };
      await user.click(local.getByRole("button", { name: "Apply changes" }));
      expect(run).toHaveBeenCalledExactlyOnceWith("computer_apply", {
        setup: { scopes: 3, bot_ids: [2, 3] },
      });
      expect(engine.grant).not.toHaveBeenCalled();
      await listShown();
      await waitFor(() => {
        expect(
          local.getByRole("button", { name: "Change access" }),
        ).toHaveFocus();
      });
    });

    it("keeps rename, withdrawal and revocation on the page of its own node", async () => {
      const user = userEvent.setup();
      const renameNode = vi.fn(() => Promise.resolve(true));
      const engine = { ...linked(studio, BROWSER.id), renameNode };
      window.history.replaceState(null, "", `${LIST}/3`);
      render(<NodesPage engine={engine} />);
      const details = within(await findPage("Studio"));
      await user.click(details.getByRole("button", { name: "Rename" }));
      await user.type(
        details.getByRole("textbox", { name: "Node name" }),
        "{End} two",
      );
      await user.click(pageBack());
      await listShown();
      expect(renameNode).toHaveBeenCalledExactlyOnceWith(
        studio.id,
        "Studio two",
        expect.any(Function),
      );
      const button = computer().getByRole("button", { name: "Node details" });
      await waitFor(() => {
        expect(button).toHaveFocus();
      });
      await user.click(button);
      const reopened = within(await findPage("Studio"));
      // The app asks its user about its access, in its own form.
      expect(reopened.queryByRole("switch")).not.toBeInTheDocument();
      expect(reopened.getByRole("button", { name: WITHDRAW })).toBeEnabled();
      await user.click(reopened.getByRole("button", { name: "Revoke" }));
      expect(engine.revoke).not.toHaveBeenCalled();
      await confirmed(user, "Revoke");
      expect(engine.revoke).toHaveBeenCalledExactlyOnceWith(studio.id);
      expect(run).not.toHaveBeenCalled();

      await user.click(reopened.getByRole("button", { name: /^Edit access/ }));
      expect(window.location.pathname).toBe(`${LIST}/3/scopes`);
      expect(
        await computer().findByRole("button", { name: "Apply changes" }),
      ).toBeVisible();
      await waitFor(() => {
        expect(queryPage("Studio")).toBeNull();
      });
    });

    it("waits for the app to identify a linked node before showing its access form", async () => {
      window.history.replaceState(null, "", `${LIST}/3/scopes`);
      const engine = fakeEngine([studio], { devices: [] });
      render(<NodesPage engine={engine} />);
      // Before the first computer_info promise resolves, neither list
      // identifies Studio as this computer. Don't flash a server editor.
      expect(queryPage("Studio")).toBeNull();
      const local = computer();
      expect(
        await local.findByRole("button", { name: "Apply changes" }),
      ).toBeVisible();
      expect(screen.getByText("Studio")).toBe(local.getByText("Studio"));
      expect(queryPage("Studio")).toBeNull();
      expect(engine.grant).not.toHaveBeenCalled();
      expect(run).not.toHaveBeenCalled();
    });

    it("reviews a withdrawn grant inline without restoring any permission by default", async () => {
      const user = userEvent.setup();
      const engine = linked(studio, BROWSER.id);
      const { rerender } = render(<NodesPage engine={engine} />);
      const local = computer();
      await local.findByRole("button", { name: "Change access" });
      function updateGrant(scopes: number) {
        snapshot = { ...stopped, granted_scopes: scopes };
        const nodes = engine.nodes.map((node) =>
          node.id === studio.id ? { ...node, scopes, supported: 31 } : node,
        );
        rerender(<NodesPage engine={{ ...engine, nodes }} />);
      }
      updateGrant(0);
      expect(await local.findByText("Pending approval")).toBeVisible();
      expect(
        await local.findByRole("group", { name: "Off on the server" }),
      ).toHaveTextContent("Files");
      const review = local.getByRole("button", { name: /access|review/iu });
      expect(review).toHaveAccessibleName("Review access");
      await user.click(review);
      expect(queryPage("Studio")).toBeNull();
      const apply = local.getByRole("button", { name: "Apply changes" });
      expect(apply).toBeDisabled();
      const files = local.getByRole("checkbox", { name: "Files" });
      expect(files).not.toBeChecked();
      await user.click(files);
      expect(run).not.toHaveBeenCalled();
      snapshot = { ...stopped, granted_scopes: 2 };
      await user.click(apply);
      expect(run).toHaveBeenCalledExactlyOnceWith("computer_apply", {
        setup: { scopes: 2, bot_ids: null },
      });
      expect(engine.grant).not.toHaveBeenCalled();
      updateGrant(2);
      await listShown();
      expect(local.getByText("Approved")).toBeVisible();
      expect(
        await local.findByRole("group", { name: "Saved access" }),
      ).toHaveTextContent("Files");
      expect(
        local.getByRole("button", { name: "Change access" }),
      ).toBeEnabled();
    });

    it.each([
      [studio.scopes, "Change access"],
      [0, "Review access"],
    ] as const)(
      "opens a direct link with grant %i inline and returns focus to %s on Cancel",
      async (scopes, name) => {
        const user = userEvent.setup();
        snapshot = { ...stopped, granted_scopes: scopes };
        window.history.replaceState(null, "", `${LIST}/3/scopes`);
        const engine = linked({ ...studio, scopes }, BROWSER.id);
        render(<NodesPage engine={engine} />);
        expect(queryPage("Studio")).toBeNull();
        const local = computer();
        const permissions = await local.findByRole("group", {
          name: "Permissions",
        });
        expect(permissions).toHaveFocus();
        expect(queryPage("Studio")).toBeNull();
        expect(window.location.pathname).toBe(`${LIST}/3/scopes`);
        await user.click(local.getByRole("checkbox", { name: "Shell" }));
        await user.click(local.getByRole("button", { name: "Cancel" }));
        await listShown();
        await waitFor(() => {
          expect(local.getByRole("button", { name })).toHaveFocus();
        });
        expect(permissions).not.toBeInTheDocument();
        expect(engine.grant).not.toHaveBeenCalled();
        expect(run).not.toHaveBeenCalled();
      },
    );

    it("edits another paired computer's grant on its page", async () => {
      const user = userEvent.setup();
      const engine = linked(studio);
      snapshot = { ...stopped, node_id: 4 };
      render(<NodesPage engine={engine} />);
      await computer().findByText("Attic");
      const edit = within(await openPage(user, "Studio"));
      const shell = edit.getByRole("switch", { name: "Shell" });
      expect(shell).toBeChecked();
      await user.click(shell);
      await user.click(edit.getByRole("button", { name: "Save" }));
      expect(lastGrant(engine)).toEqual([studio.id, 2, undefined]);
      expect(run).not.toHaveBeenCalled();
    });
  });

  it("is started only at its own computer", async () => {
    const user = userEvent.setup();
    render(<NodesPage engine={linked(studio)} />);
    const start = "Start it from the Croffle menu on that computer.";
    const other = within(await openPage(user, "Attic"));
    expect(other.queryByText(start)).toBeNull();
    await user.click(pageBack());
    await listShown();
    const page = within(await openPage(user, "Studio"));
    expect(page.getByText(start)).toBeVisible();
    expect(
      page.getByRole("button", { name: "Open device Safari on macOS" }),
    ).toBeVisible();
  });

  it("tells which granted scopes its computer does not offer", async () => {
    const user = userEvent.setup();
    const online = { ...studio, effective: 2, online: true };
    const { rerender } = render(<NodesPage engine={linked(online)} />);
    const note = "Unavailable on that computer: Shell.";
    expect(row("Studio")).toHaveTextContent("Not available: Shell");
    // Paired by hand, it may lack a scope for other reasons.
    expect(row("Attic")).not.toHaveTextContent("Not available");
    await openPage(user, "Studio");
    expect(screen.getByText(note)).toBeVisible();
    rerender(<NodesPage engine={linked({ ...online, scopes: 2 })} />);
    expect(screen.queryByText(note)).toBeNull();
  });
});

describe("the nodes among the devices", () => {
  const DEVICES = "/settings/devices";
  const page = (engine: NodesEngine) => (
    <InSettings>
      <DeviceNodes engine={engine} bots={BOTS} currentId={BROWSER.id} />
    </InSettings>
  );

  it("lists them all, and opens and closes each over Devices", async () => {
    window.history.replaceState(null, "", DEVICES);
    const user = userEvent.setup();
    render(page(fakeEngine([studio, { ...attic, scopes: 0 }])));
    expect(
      within(screen.getByRole("list", { name: "Nodes" }))
        .getAllByRole("group")
        .map((group) => group.getAttribute("aria-label")),
    ).toEqual(["Studio", "Attic"]);
    expect(screen.getByRole("button", { name: "Add node" })).toBeEnabled();
    await openPage(user, "Attic");
    expect(window.location.pathname).toBe(`${DEVICES}/4`);
    await user.click(pageBack());
    await waitFor(() => {
      expect(window.location.pathname).toBe(DEVICES);
      expect(opener("Attic")).toHaveFocus();
    });
  });

  it("opens the node that an older link to a device names", async () => {
    window.history.replaceState(null, "", `${DEVICES}/3`);
    render(page(fakeEngine([studio])));
    expect(await findPage("Studio")).toBeVisible();
    expect(window.location.pathname).toBe(`${DEVICES}/3`);
  });

  it("leaves another device's address alone", () => {
    window.history.replaceState(null, "", `${DEVICES}/1`);
    render(page(fakeEngine([studio])));
    expect(queryPage("Studio")).toBeNull();
    expect(window.location.pathname).toBe(`${DEVICES}/1`);
  });
});
