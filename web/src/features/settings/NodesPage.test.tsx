import { invoke } from "@tauri-apps/api/core";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Bot, Device, NodeInfo } from "../connection";
import { MESSAGES } from "../connection/client";
import type { Computer } from "../shell/computer";
import { NodesPage as Page, type NodesEngine } from "./NodesPage";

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
  return <Page engine={engine} bots={BOTS} currentId={BROWSER.id} />;
}

const LIST = "/settings/nodes";
const PAIRED = Date.UTC(2026, 11, 1, 9, 30);
const CONNECTED = Date.UTC(2026, 11, 19, 14, 5);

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

/** A node's row. The list is out of reach while a dialog is open. */
function row(name: string): HTMLElement {
  return screen.getByRole("group", { name });
}

/** Both node groups, also behind a dialog. */
function listBehind(): HTMLElement {
  return screen.getByRole("region", { name: "Nodes", hidden: true });
}

/** What each button of a row opens, by the start of its title. */
const TITLES = {
  Details: "Details",
  "Edit access": "Edit access",
  Review: "Review access",
} as const;
type Opener = keyof typeof TITLES;

function opener(name: string, button: Opener): HTMLElement {
  return within(row(name)).getByRole("button", { name: button });
}

/** The dialog that `button` in the row of `name` opens. */
function dialogOf(name: string, button: Opener): HTMLElement {
  return screen.getByRole("dialog", { name: `${TITLES[button]} · ${name}` });
}

async function openDialog(
  user: UserEvent,
  name: string,
  button: Opener,
): Promise<HTMLElement> {
  const toggle = within(row(name)).queryByRole("button", {
    expanded: false,
  });
  if (toggle !== null) await user.click(toggle);
  await user.click(opener(name, button));
  return dialogOf(name, button);
}

/** Waits until the list is back; the step back in the history ends later. */
async function listShown(): Promise<void> {
  await waitFor(() => {
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(window.location.pathname).toBe(LIST);
  });
}

async function closeDialog(user: UserEvent): Promise<void> {
  await user.click(screen.getByRole("button", { name: "Close" }));
  await listShown();
}

/** The same with choices in it that are not saved. */
async function discardDialog(user: UserEvent): Promise<void> {
  await user.click(screen.getByRole("button", { name: "Close" }));
  await user.click(screen.getByRole("button", { name: "Discard" }));
  await listShown();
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

/** The scopes `node` shows as granted. */
function allowedScopes(node: HTMLElement): string[] {
  const group = within(node).getByRole("group", { name: "Allowed scopes" });
  return ["Shell", "Files", "Screen", "Browser", "MCP"].filter(
    (scope) => within(group).queryByText(scope) !== null,
  );
}

/** The node, scopes, and bots, if any, of the last grant asked for. */
function lastGrant(engine: NodesEngine) {
  return vi.mocked(engine.grant).mock.lastCall?.slice(0, 3);
}

describe("node grants", () => {
  it("approves a pending node with the chosen scopes", async () => {
    const user = userEvent.setup();
    const pending = { id: 7, scopes: 0, online: true, name: "Studio" };
    const engine = fakeEngine([pending]);
    const { rerender } = render(<NodesPage engine={engine} />);
    const node = row("Studio");
    expect(node).toHaveTextContent("Pending approval");
    expect(node).not.toHaveTextContent(/online|offline/i);

    const review = await openDialog(user, "Studio", "Review");
    // Looking at it grants nothing.
    expect(engine.grant).not.toHaveBeenCalled();
    for (const name of ["Shell", "Files", "Screen"]) {
      expect(within(review).getByRole("checkbox", { name })).toBeChecked();
    }
    await user.click(within(review).getByRole("checkbox", { name: "Files" }));
    await user.click(
      within(review).getByRole("button", { name: "Approve node" }),
    );
    expect(engine.grant).toHaveBeenCalledTimes(1);
    expect(lastGrant(engine)).toEqual([7, 5, undefined]);
    // Not applied locally: it stays pending until the engine reports it.
    expect(dialogOf("Studio", "Review")).toBeVisible();
    expect(listBehind()).toHaveTextContent("Pending approval");

    rerender(
      <NodesPage engine={{ ...engine, nodes: [{ ...pending, scopes: 5 }] }} />,
    );
    await listShown();
    const approved = row("Studio");
    expect(approved).toHaveTextContent("Approved");
    expect(allowedScopes(approved)).toEqual(["Shell", "Screen"]);
    // The Review button is gone; the one in its place takes the focus.
    await waitFor(() => {
      expect(opener("Studio", "Edit access")).toHaveFocus();
    });
  });

  it.each([
    ["a current engine", { effective: 0, supported: 31 }, 31],
    ["an engine from before MCP", { effective: 0 }, 15],
    ["an engine from before Browser", {}, 7],
  ])(
    "starts an approval with every scope %s can grant",
    async (_, told, all) => {
      const user = userEvent.setup();
      const engine = fakeEngine([{ id: 7, scopes: 0, online: true, ...told }]);
      render(<NodesPage engine={engine} />);
      await openDialog(user, "Unnamed node", "Review");
      for (const [name, bit] of [
        ["Shell", 1],
        ["Files", 2],
        ["Screen", 4],
        ["Browser", 8],
        ["MCP", 16],
      ] as const) {
        const box = screen.queryByRole("checkbox", { name });
        if ((all & bit) === 0) expect(box).not.toBeInTheDocument();
        else expect(box).toBeChecked();
      }
      await user.click(screen.getByRole("button", { name: "Approve node" }));
      expect(lastGrant(engine)).toEqual([7, all, undefined]);
    },
  );

  it("grants none of the scopes cleared before the approval", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([
      { id: 7, scopes: 0, effective: 0, supported: 31, online: true },
    ]);
    render(<NodesPage engine={engine} />);
    await openDialog(user, "Unnamed node", "Review");
    const approve = screen.getByRole("button", { name: "Approve node" });
    for (const name of ["Browser", "MCP"]) {
      await user.click(screen.getByRole("checkbox", { name }));
    }
    await user.click(approve);
    expect(lastGrant(engine)).toEqual([7, 7, undefined]);

    // MCP needs no other scope.
    for (const name of ["Shell", "Files", "Screen", "MCP"]) {
      await user.click(screen.getByRole("checkbox", { name }));
    }
    await user.click(approve);
    expect(lastGrant(engine)).toEqual([7, 16, undefined]);
  });

  it("starts an edit with the granted scopes only", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([
      { id: 3, scopes: 23, effective: 23, supported: 31, online: true },
    ]);
    render(<NodesPage engine={engine} />);
    await user.click(
      within(row("Unnamed node")).getByRole("button", { expanded: false }),
    );
    expect(allowedScopes(row("Unnamed node"))).toEqual([
      "Shell",
      "Files",
      "Screen",
      "MCP",
    ]);
    const edit = within(await openDialog(user, "Unnamed node", "Edit access"));
    expect(edit.getByRole("checkbox", { name: "MCP" })).toBeChecked();
    expect(edit.getByRole("checkbox", { name: "Browser" })).not.toBeChecked();
    await user.click(edit.getByRole("checkbox", { name: "Shell" }));
    await user.click(edit.getByRole("button", { name: "Save access" }));
    expect(lastGrant(engine)).toEqual([3, 22, undefined]);
  });

  it.each(["Details", "Edit access"] as const)(
    "tells in the list and in %s when an online node does not offer the MCP it is allowed",
    async (view) => {
      const user = userEvent.setup();
      const node = {
        id: 3,
        scopes: 17,
        effective: 1,
        supported: 31,
        online: true,
      };
      const engine = fakeEngine([node]);
      const { rerender } = render(<NodesPage engine={engine} />);
      const hint = /not offering MCP/;
      const short = "Not available: MCP";
      expect(row("Unnamed node")).toHaveTextContent(short);
      // The list keeps to the short form.
      expect(screen.queryByText(hint)).not.toBeInTheDocument();
      const dialog = await openDialog(user, "Unnamed node", view);
      expect(within(dialog).getByText(hint)).toBeVisible();
      for (const change of [
        { effective: 17 },
        { effective: 0, online: false },
        { scopes: 1 },
      ]) {
        rerender(
          <NodesPage engine={{ ...engine, nodes: [{ ...node, ...change }] }} />,
        );
        expect(screen.queryByText(hint)).not.toBeInTheDocument();
        expect(listBehind()).not.toHaveTextContent(short);
      }
      // The last change is one of the grant, which ends an edit.
      if (view === "Edit access") await listShown();
    },
  );

  it("does not approve a node with no scope chosen", async () => {
    const user = userEvent.setup();
    render(
      <NodesPage engine={fakeEngine([{ id: 2, scopes: 0, online: false }])} />,
    );
    expect(row("Unnamed node")).toHaveTextContent("Offline");
    const review = within(await openDialog(user, "Unnamed node", "Review"));
    for (const name of ["Shell", "Files", "Screen"]) {
      await user.click(review.getByRole("checkbox", { name }));
    }
    expect(review.getByRole("button", { name: "Approve node" })).toBeDisabled();
  });

  it("edits and withdraws the scopes of an approved node", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([{ id: 3, scopes: 7, online: true }]);
    const { rerender } = render(<NodesPage engine={engine} />);

    const edit = within(await openDialog(user, "Unnamed node", "Edit access"));
    await user.click(edit.getByRole("checkbox", { name: "Screen" }));
    await user.click(edit.getByRole("button", { name: "Save access" }));
    expect(lastGrant(engine)).toEqual([3, 3, undefined]);
    // The dialog closes only once the engine reports the change.
    expect(dialogOf("Unnamed node", "Edit access")).toBeVisible();
    rerender(
      <NodesPage
        engine={{ ...engine, nodes: [{ id: 3, scopes: 3, online: true }] }}
      />,
    );
    await listShown();
    expect(allowedScopes(row("Unnamed node"))).toEqual(["Shell", "Files"]);
    await waitFor(() => {
      expect(opener("Unnamed node", "Edit access")).toHaveFocus();
    });

    const details = within(await openDialog(user, "Unnamed node", "Details"));
    await user.click(details.getByRole("button", { name: "Withdraw" }));
    expect(engine.grant).toHaveBeenCalledTimes(1);
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(engine.grant).toHaveBeenCalledTimes(1);
    const withdraw = details.getByRole("button", { name: "Withdraw" });
    await waitFor(() => {
      expect(withdraw).toHaveFocus();
    });
    await user.click(withdraw);
    await user.click(screen.getByRole("button", { name: "Withdraw scopes" }));
    expect(lastGrant(engine)).toEqual([3, 0, undefined]);
  });

  it("drops an open form when another device changes the grant", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([{ id: 3, scopes: 7, online: true }]);
    const { rerender } = render(<NodesPage engine={engine} />);
    await openDialog(user, "Unnamed node", "Edit access");
    await user.click(screen.getByRole("checkbox", { name: "Files" }));

    rerender(
      <NodesPage
        engine={{ ...engine, nodes: [{ id: 3, scopes: 4, online: true }] }}
      />,
    );
    await listShown();
    expect(allowedScopes(row("Unnamed node"))).toEqual(["Screen"]);
    expect(engine.grant).not.toHaveBeenCalled();
    await openDialog(user, "Unnamed node", "Edit access");
    expect(screen.getByRole("checkbox", { name: "Screen" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Shell" })).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Files" })).not.toBeChecked();
  });

  it("keeps known nodes readable but unchangeable while offline", async () => {
    const user = userEvent.setup();
    render(
      <NodesPage
        engine={fakeEngine(
          [
            { id: 5, scopes: 0, online: true, name: "Attic" },
            { id: 6, scopes: 3, online: true, name: "Studio" },
          ],
          {
            status: "offline",
            error: MESSAGES.unreachable,
            renameNode: vi.fn(() => Promise.resolve(true)),
          },
        )}
      />,
    );
    expect(screen.getByRole("button", { name: "Add node" })).toBeDisabled();
    // The lost connection has its own notice; it is no failure of this page.
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    for (const [name, removals] of [
      ["Attic", ["Revoke"]],
      ["Studio", ["Withdraw", "Revoke"]],
    ] as const) {
      const details = within(await openDialog(user, name, "Details"));
      for (const removal of removals) {
        expect(details.getByRole("button", { name: removal })).toBeDisabled();
      }
      expect(
        details.getByRole("textbox", { name: "Node name" }),
      ).toBeDisabled();
      // Its last known state may be stale by now, so it is not repeated.
      expect(details.queryByText("Online")).not.toBeInTheDocument();
      expect(details.getByText("Unknown")).toBeVisible();
      await closeDialog(user);
    }
    for (const [name, button, submit] of [
      ["Attic", "Review", "Approve node"],
      ["Studio", "Edit access", "Save access"],
    ] as const) {
      const form = within(await openDialog(user, name, button));
      expect(form.getByRole("checkbox", { name: "Shell" })).toBeChecked();
      for (const box of form.getAllByRole("checkbox")) {
        expect(box).toBeDisabled();
      }
      expect(form.getByRole("button", { name: submit })).toBeDisabled();
      await user.click(form.getByRole("button", { name: "Cancel" }));
      await listShown();
    }
  });
});

describe("node bots", () => {
  const studio = {
    id: 3,
    scopes: 7,
    bot_ids: null,
    online: true,
    name: "Studio",
  } satisfies NodeInfo;
  const button = (name: string) => screen.getByRole("button", { name });
  const box = (name: string) => screen.getByRole("checkbox", { name });
  const allowedBots = () => screen.getByRole("group", { name: "Allowed bots" });

  it("approves a node for the chosen bots in the same step", async () => {
    const user = userEvent.setup();
    const pending = { ...studio, scopes: 0 };
    const engine = fakeEngine([pending]);
    const { rerender } = render(<NodesPage engine={engine} />);
    await openDialog(user, "Studio", "Review");
    expect(box("All")).toBeChecked();
    for (const { name } of BOTS) expect(box(name)).toBeChecked();
    await user.click(box("All"));
    expect(box("All")).not.toBeChecked();
    for (const { name } of BOTS) expect(box(name)).not.toBeChecked();
    await user.click(box("Atlas"));
    await user.click(box("Juniper"));
    await user.click(button("Approve node"));
    expect(engine.grant).toHaveBeenCalledTimes(1);
    expect(lastGrant(engine)).toEqual([3, 7, [1, 3]]);

    rerender(
      <NodesPage
        engine={{ ...engine, nodes: [{ ...studio, bot_ids: [1, 3] }] }}
      />,
    );
    await listShown();
    expect(allowedBots()).toHaveTextContent("2 bots");
  });

  it.each<[readonly number[] | null, string]>([
    [null, "All bots, including new ones"],
    [[], "No bots"],
    [[2], "1 bot"],
  ])("sums up the bots %j of an approved node", (botIds, text) => {
    render(<NodesPage engine={fakeEngine([{ ...studio, bot_ids: botIds }])} />);
    expect(row("Studio")).toHaveTextContent(text);
  });

  it("changes the bots alone, and sends them only when they changed", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([{ ...studio, bot_ids: [2] }]);
    render(<NodesPage engine={engine} />);
    await openDialog(user, "Studio", "Edit access");
    expect(box("All")).not.toBeChecked();
    expect(box("Maple")).toBeChecked();
    expect(button("Save access")).toBeDisabled();

    await user.click(box("Juniper"));
    await user.click(button("Save access"));
    expect(lastGrant(engine)).toEqual([3, 7, [1, 2]]);

    await user.click(box("Juniper"));
    expect(button("Save access")).toBeDisabled();
    await user.click(box("Files"));
    await user.click(button("Save access"));
    expect(lastGrant(engine)).toEqual([3, 5, undefined]);

    await user.click(box("Maple"));
    await user.click(button("Save access"));
    expect(lastGrant(engine)).toEqual([3, 5, []]);

    await user.click(box("All"));
    for (const { name } of BOTS) expect(box(name)).toBeChecked();
    expect(engine.grant).toHaveBeenCalledTimes(3);
    await user.click(button("Save access"));
    expect(lastGrant(engine)).toEqual([3, 5, null]);
  });

  it("leaves out one of all bots, and never takes every bot checked for All", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([studio]);
    render(<NodesPage engine={engine} />);
    await openDialog(user, "Studio", "Edit access");
    await user.click(box("Maple"));
    expect(box("All")).not.toBeChecked();
    expect(box("Maple")).not.toBeChecked();
    expect(box("Juniper")).toBeChecked();
    expect(box("Atlas")).toBeChecked();
    expect(engine.grant).not.toHaveBeenCalled();
    await user.click(button("Save access"));
    expect(lastGrant(engine)).toEqual([3, 7, [1, 3]]);

    // A bot created later would not get the node.
    await user.click(box("Maple"));
    expect(box("All")).not.toBeChecked();
    await user.click(button("Save access"));
    expect(lastGrant(engine)).toEqual([3, 7, [1, 2, 3]]);
  });

  it("keeps a chosen bot that the roster does not hold yet", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([{ ...studio, bot_ids: [2, 9] }]);
    render(<NodesPage engine={engine} />);
    expect(row("Studio")).toHaveTextContent("2 bots");
    await openDialog(user, "Studio", "Edit access");
    await user.click(box("Atlas"));
    await user.click(button("Save access"));
    expect(lastGrant(engine)).toEqual([3, 7, [2, 3, 9]]);
  });

  it("keeps the choices over a refresh, but not over a change elsewhere", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([{ ...studio, bot_ids: [2] }]);
    const { rerender } = render(<NodesPage engine={engine} />);
    await openDialog(user, "Studio", "Edit access");
    await user.click(box("Juniper"));

    rerender(
      <NodesPage
        engine={{
          ...engine,
          nodes: [{ ...studio, bot_ids: [2], online: false }],
        }}
      />,
    );
    expect(box("Juniper")).toBeChecked();

    rerender(
      <NodesPage
        engine={{ ...engine, nodes: [{ ...studio, bot_ids: [3] }] }}
      />,
    );
    await listShown();
    await openDialog(user, "Studio", "Edit access");
    expect(box("Juniper")).not.toBeChecked();
    expect(box("Maple")).not.toBeChecked();
    expect(box("Atlas")).toBeChecked();
  });

  it("sends one save at a time and keeps the choices when it fails", async () => {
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
    await openDialog(user, "Studio", "Edit access");
    await user.click(box("All"));
    await user.click(box("Maple"));
    await user.click(button("Save access"));
    await user.click(button("Save access"));
    expect(grant).toHaveBeenCalledTimes(1);
    expect(box("Maple")).toBeDisabled();

    await act(async () => {
      // It is seen here, so the engine need not show it.
      expect(grant.mock.lastCall?.[3]?.(MESSAGES.requestFailed)).toBe(true);
      answer(false);
      await Promise.resolve();
    });
    expect(
      within(dialogOf("Studio", "Edit access")).getByRole("alert"),
    ).toHaveTextContent(MESSAGES.requestFailed);
    expect(box("Maple")).toBeEnabled();
    expect(box("Maple")).toBeChecked();
    expect(button("Save access")).toHaveFocus();

    await user.click(button("Save access"));
    expect(grant).toHaveBeenCalledTimes(2);
    expect(lastGrant(engine)).toEqual([3, 7, [2]]);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it.each([
    ["a save", "Edit access", ["Screen", "Save access"]],
    ["a withdrawal", "Details", ["Withdraw", "Withdraw scopes"]],
  ] as const)(
    "leaves the failure of %s to the engine once its dialog is closed",
    async (_, view, [first, second]) => {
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
      await openDialog(user, "Studio", view);
      await user.click(view === "Details" ? button(first) : box(first));
      await user.click(button(second));
      // The save goes on, so closing meanwhile has nothing to ask.
      if (view === "Details") await user.click(button("Cancel"));
      await closeDialog(user);
      await act(async () => {
        expect(grant.mock.lastCall?.[3]?.(MESSAGES.requestFailed)).toBe(false);
        answer(false);
        await Promise.resolve();
      });

      // Neither the refused choice nor its failure comes back.
      await openDialog(user, "Studio", "Edit access");
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      expect(box("Screen")).toBeChecked();
      expect(box("Screen")).toBeEnabled();
      expect(grant).toHaveBeenCalledTimes(1);
    },
  );

  it("keeps the bots when the scopes are withdrawn and approved again", async () => {
    const user = userEvent.setup();
    const limited = { ...studio, bot_ids: [2] };
    const engine = fakeEngine([limited]);
    const { rerender } = render(<NodesPage engine={engine} />);
    await openDialog(user, "Studio", "Details");
    await user.click(button("Withdraw"));
    await user.click(button("Withdraw scopes"));
    expect(lastGrant(engine)).toEqual([3, 0, undefined]);

    rerender(
      <NodesPage engine={{ ...engine, nodes: [{ ...limited, scopes: 0 }] }} />,
    );
    // The details stay, with nothing left in them to withdraw.
    const details = dialogOf("Studio", "Details");
    expect(
      within(details).queryByRole("button", { name: /^Withdraw/ }),
    ).not.toBeInTheDocument();
    await waitFor(() => {
      expect(details).toContainElement(document.activeElement as HTMLElement);
    });
    await closeDialog(user);
    await openDialog(user, "Studio", "Review");
    expect(box("All")).not.toBeChecked();
    expect(box("Maple")).toBeChecked();
    await user.click(button("Approve node"));
    expect(lastGrant(engine)).toEqual([3, 7, undefined]);
  });

  it("offers no bots on an engine that does not tell them", async () => {
    const user = userEvent.setup();
    render(
      <NodesPage
        engine={fakeEngine([
          { id: 3, scopes: 7, online: true, name: "Studio" },
          { id: 4, scopes: 0, online: true, name: "Attic" },
        ])}
      />,
    );
    expect(
      screen.queryByRole("group", { name: "Allowed bots" }),
    ).not.toBeInTheDocument();
    for (const [name, view] of [
      ["Studio", "Edit access"],
      ["Attic", "Review"],
    ] as const) {
      await openDialog(user, name, view);
      expect(box("Shell")).toBeChecked();
      expect(
        screen.queryByRole("group", { name: "Bot access" }),
      ).not.toBeInTheDocument();
      await closeDialog(user);
    }
  });
});

describe("node links", () => {
  const studio = { id: 3, scopes: 7, online: true, name: "Studio" };
  const attic = { id: 4, scopes: 7, online: true, name: "Attic" };

  it("opens one dialog at a time and goes through them with Back and Forward", async () => {
    onPhone();
    const user = userEvent.setup();
    const engine = fakeEngine([studio, attic]);
    render(<NodesPage engine={engine} />);
    await openDialog(user, "Studio", "Details");
    expect(window.location.pathname).toBe("/settings/nodes/3");
    window.history.back();
    await listShown();
    await waitFor(() => {
      expect(opener("Studio", "Details")).toHaveFocus();
    });

    await openDialog(user, "Studio", "Edit access");
    expect(window.location.pathname).toBe("/settings/nodes/3/scopes");
    expect(screen.getAllByRole("dialog", { hidden: true })).toHaveLength(1);
    await user.click(screen.getByRole("checkbox", { name: "Files" }));
    window.history.back();
    await listShown();
    await waitFor(() => {
      expect(opener("Studio", "Edit access")).toHaveFocus();
    });
    window.history.forward();
    // The choice made before is still there, and still not saved.
    expect(
      await screen.findByRole("checkbox", { name: "Files" }),
    ).not.toBeChecked();
    expect(dialogOf("Studio", "Edit access")).toBeVisible();
    expect(engine.grant).not.toHaveBeenCalled();

    // It is a choice for that node only.
    await discardDialog(user);
    await openDialog(user, "Attic", "Edit access");
    expect(screen.getByRole("checkbox", { name: "Files" })).toBeChecked();
  });

  it.each([
    ["Cancel", "a wide window"],
    ["Close", "a wide window"],
    ["Escape", "a wide window"],
    ["Close", "a phone"],
    ["Escape", "a phone"],
  ])("discards the choices with %s on %s", async (way, on) => {
    if (on === "a phone") onPhone();
    const user = userEvent.setup();
    const engine = fakeEngine([
      { ...studio, bot_ids: null },
      { ...attic, bot_ids: null },
    ]);
    render(<NodesPage engine={engine} />);
    const edit = within(await openDialog(user, "Attic", "Edit access"));
    await user.click(edit.getByRole("checkbox", { name: "Files" }));
    await user.click(edit.getByRole("checkbox", { name: "All" }));
    if (way === "Escape") await user.keyboard("{Escape}");
    else await user.click(edit.getByRole("button", { name: way }));
    if (way !== "Cancel") {
      // Only Cancel says that they go; the others ask first.
      await user.click(screen.getByRole("button", { name: "Keep editing" }));
      expect(edit.getByRole("checkbox", { name: "Files" })).not.toBeChecked();
      await user.keyboard("{Escape}");
      await user.click(screen.getByRole("button", { name: "Discard" }));
    }
    await listShown();
    await waitFor(() => {
      expect(opener("Attic", "Edit access")).toHaveFocus();
    });
    expect(engine.grant).not.toHaveBeenCalled();

    await openDialog(user, "Attic", "Edit access");
    expect(screen.getByRole("checkbox", { name: "Files" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "All" })).toBeChecked();
    expect(screen.getByRole("button", { name: "Save access" })).toBeDisabled();
  });

  it("does not bring back a withdraw confirmation with the details", async () => {
    onPhone();
    const user = userEvent.setup();
    render(<NodesPage engine={fakeEngine([studio])} />);
    await openDialog(user, "Studio", "Details");
    const withdraw = () => screen.queryByRole("button", { name: "Withdraw" });
    const confirmation = () =>
      screen.queryByRole("button", { name: "Withdraw scopes" });
    await user.click(screen.getByRole("button", { name: "Withdraw" }));
    expect(confirmation()).toBeVisible();
    // It covers the button, and is not in the address.
    expect(withdraw()).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/settings/nodes/3");

    window.history.back();
    await listShown();
    window.history.forward();
    await waitFor(() => {
      expect(withdraw()).toBeVisible();
    });
    expect(confirmation()).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Withdraw" }));
    await user.keyboard("{Escape}");
    await closeDialog(user);
    await openDialog(user, "Studio", "Details");
    expect(withdraw()).toBeVisible();
    expect(confirmation()).not.toBeInTheDocument();
  });

  it("leaves the address of a node only once both lists lack it", () => {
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
    expect(window.location.pathname).toBe(LIST);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("opens a linked node once its list loads and keeps it over a refresh", async () => {
    window.history.replaceState(null, "", "/settings/nodes/4/scopes");
    const user = userEvent.setup();
    const { rerender } = render(
      <NodesPage engine={fakeEngine([], { devices: [] })} />,
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    rerender(<NodesPage engine={fakeEngine([studio, attic])} />);
    const dialog = dialogOf("Attic", "Edit access");
    const files = within(dialog).getByRole("checkbox", { name: "Files" });
    await user.click(files);
    rerender(
      <NodesPage engine={fakeEngine([studio, { ...attic, online: false }])} />,
    );
    expect(dialogOf("Attic", "Edit access")).toBe(dialog);
    expect(files).not.toBeChecked();
    expect(files).toHaveFocus();

    // Nothing here opened it, so the list takes its place in the history.
    await discardDialog(user);
    await waitFor(() => {
      expect(opener("Attic", "Edit access")).toHaveFocus();
    });
  });

  it.each([
    ["/settings/nodes/3", 7, "Details · Studio"],
    ["/settings/nodes/3", 0, "Details · Studio"],
    ["/settings/nodes/3/scopes", 7, "Edit access · Studio"],
    ["/settings/nodes/3/scopes", 0, "Review access · Studio"],
  ])("opens %s of a node with the scopes %i as %s", (path, scopes, name) => {
    window.history.replaceState(null, "", path);
    const engine = fakeEngine([{ ...studio, scopes }, attic]);
    render(<NodesPage engine={engine} />);
    expect(screen.getAllByRole("dialog")).toEqual([
      screen.getByRole("dialog", { name }),
    ]);
    expect(window.location.pathname).toBe(path);
    expect(engine.grant).not.toHaveBeenCalled();
  });

  it("closes linked scopes once another device changes the grant", async () => {
    window.history.replaceState(null, "", "/settings/nodes/3/scopes");
    const engine = fakeEngine([studio]);
    const { rerender } = render(<NodesPage engine={engine} />);
    expect(screen.getByRole("button", { name: "Save access" })).toBeVisible();
    rerender(
      <NodesPage engine={{ ...engine, nodes: [{ ...studio, scopes: 4 }] }} />,
    );
    await listShown();
    expect(allowedScopes(row("Studio"))).toEqual(["Screen"]);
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

  it("keeps the current device's node in the regular list outside the desktop app", async () => {
    const user = userEvent.setup();
    render(<NodesPage engine={linked(studio, BROWSER.id)} />);
    expect(screen.queryByRole("region", { name: "This computer" })).toBeNull();
    await user.click(
      within(row("Studio")).getByRole("button", { expanded: false }),
    );
    expect(opener("Studio", "Details")).toBeVisible();
    await openDialog(user, "Studio", "Edit access");
    expect(window.location.pathname).toBe(`${LIST}/3/scopes`);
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
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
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

    it("keeps rename, withdrawal and revocation in the linked node's details", async () => {
      const user = userEvent.setup();
      const renameNode = vi.fn(() => Promise.resolve(true));
      const engine = { ...linked(studio, BROWSER.id), renameNode };
      window.history.replaceState(null, "", `${LIST}/3`);
      render(<NodesPage engine={engine} />);
      const details = within(dialogOf("Studio", "Details"));
      await user.type(
        details.getByRole("textbox", { name: "Node name" }),
        " two",
      );
      await closeDialog(user);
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
      const reopened = within(dialogOf("Studio", "Details"));
      expect(reopened.getByRole("button", { name: "Withdraw" })).toBeEnabled();
      await user.click(reopened.getByRole("button", { name: "Revoke" }));
      const confirm = screen.getByRole("dialog", { name: "Revoke Studio?" });
      expect(engine.revoke).not.toHaveBeenCalled();
      await user.click(within(confirm).getByRole("button", { name: "Revoke" }));
      expect(engine.revoke).toHaveBeenCalledExactlyOnceWith(studio.id);
      expect(run).not.toHaveBeenCalled();
    });

    it("waits for the app to identify a linked node before showing its access form", async () => {
      window.history.replaceState(null, "", `${LIST}/3/scopes`);
      const engine = fakeEngine([studio], { devices: [] });
      render(<NodesPage engine={engine} />);
      // Before the first computer_info promise resolves, neither list
      // identifies Studio as this computer. Don't flash a server editor.
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      const local = computer();
      expect(
        await local.findByRole("button", { name: "Apply changes" }),
      ).toBeVisible();
      expect(screen.getByText("Studio")).toBe(local.getByText("Studio"));
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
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
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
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
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
        const local = computer();
        const permissions = await local.findByRole("group", {
          name: "Permissions",
        });
        expect(permissions).toHaveFocus();
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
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

    it("edits another paired computer's grant in the server dialog", async () => {
      const user = userEvent.setup();
      const engine = linked(studio);
      snapshot = { ...stopped, node_id: 4 };
      render(<NodesPage engine={engine} />);
      await computer().findByText("Attic");
      const edit = within(await openDialog(user, "Studio", "Edit access"));
      const shell = edit.getByRole("checkbox", { name: "Shell" });
      expect(shell).toBeChecked();
      await user.click(shell);
      await user.click(edit.getByRole("button", { name: "Save access" }));
      expect(lastGrant(engine)).toEqual([studio.id, 2, undefined]);
      expect(run).not.toHaveBeenCalled();
    });
  });

  it("is started only at its own computer", async () => {
    const user = userEvent.setup();
    render(<NodesPage engine={linked(studio)} />);
    const start = "Start it from the Croffle menu on that computer.";
    const attic = await openDialog(user, "Attic", "Details");
    expect(within(attic).queryByText(start)).not.toBeInTheDocument();
    await closeDialog(user);
    const details = await openDialog(user, "Studio", "Details");
    expect(within(details).getByText(start)).toBeVisible();
    expect(
      screen.queryByRole("button", { name: /start|set up/iu, hidden: true }),
    ).not.toBeInTheDocument();
  });

  it("tells which granted scopes its computer does not offer", async () => {
    const user = userEvent.setup();
    const online = { ...studio, effective: 2, online: true };
    const { rerender } = render(<NodesPage engine={linked(online)} />);
    const note = "Unavailable on that computer: Shell.";
    const short = "Not available: Shell";
    expect(row("Studio")).toHaveTextContent(short);
    // Paired by hand, it may lack a scope for other reasons.
    expect(row("Attic")).not.toHaveTextContent(short);
    for (const view of ["Details", "Edit access"] as const) {
      const attic = await openDialog(user, "Attic", view);
      expect(within(attic).queryByText(note)).not.toBeInTheDocument();
      await closeDialog(user);
      const dialog = await openDialog(user, "Studio", view);
      expect(within(dialog).getByText(note)).toBeVisible();
      await closeDialog(user);
    }

    await openDialog(user, "Studio", "Details");
    rerender(<NodesPage engine={linked({ ...online, scopes: 2 })} />);
    expect(dialogOf("Studio", "Details")).toBeVisible();
    expect(screen.queryByText(note)).not.toBeInTheDocument();
    expect(listBehind()).not.toHaveTextContent(short);
  });
});

describe("node list", () => {
  it.each<{
    node: NodeInfo;
    name: string;
  }>([
    {
      node: { id: 3, name: "Studio", scopes: 0, online: true },
      name: "Studio Pending approval",
    },
    {
      node: { id: 3, name: "Studio", scopes: 0, online: false },
      name: "Studio Pending approval Offline",
    },
    {
      node: { id: 3, name: "Studio", scopes: 7, online: true },
      name: "Studio Approved Online · Shell, Files, Screen",
    },
    {
      node: {
        id: 3,
        name: "Studio",
        scopes: 7,
        online: false,
        bot_ids: [1, 2],
      },
      name: "Studio Approved Offline · Shell, Files, Screen · 2 bots",
    },
    {
      node: {
        id: 3,
        name: "Studio",
        scopes: 16,
        online: true,
        effective: 0,
        bot_ids: null,
      },
      name: "Studio Approved Online · MCP · All bots, including new ones Not available: MCP",
    },
  ])("$name includes its full visible summary", async ({ node, name }) => {
    const user = userEvent.setup();
    render(<NodesPage engine={fakeEngine([node])} />);
    const disclosure = within(row("Studio")).getByRole("button", {
      expanded: false,
    });
    expect(disclosure).toHaveAccessibleName(name);
    await user.click(disclosure);
    expect(disclosure).toHaveAccessibleName(name);
    expect(disclosure).toHaveAttribute("aria-expanded", "true");
  });

  it("separates connected and pending nodes and acts on the right one of equal names", async () => {
    // Numbered in the engine's order, so approving one renames neither.
    const user = userEvent.setup();
    const engine = fakeEngine([
      { id: 2, scopes: 7, online: true, name: "Studio" },
      { id: 3, scopes: 7, online: true, hostname: "studio.example" },
      { id: 9, scopes: 0, online: true, name: "Studio" },
    ]);
    const { rerender } = render(<NodesPage engine={engine} />);
    const connectedList = within(
      screen.getByRole("region", { name: "Connected computers" }),
    ).getByRole("list", { name: "Connected computers" });
    const pendingList = within(
      screen.getByRole("region", { name: "Pending approval" }),
    ).getByRole("list", { name: "Pending approval" });
    expect(screen.getAllByRole("list")).toEqual([pendingList, connectedList]);
    const connected = within(connectedList);
    const pending = within(pendingList);
    expect(connected.getByRole("group", { name: "Studio (1)" })).toBeVisible();
    expect(
      connected.getByRole("group", { name: "studio.example" }),
    ).toBeVisible();
    expect(
      connected.queryByRole("group", { name: "Studio (2)" }),
    ).not.toBeInTheDocument();
    expect(pending.getByRole("group", { name: "Studio (2)" })).toBeVisible();
    expect(
      pending.queryByRole("group", { name: "Studio (1)" }),
    ).not.toBeInTheDocument();

    await openDialog(user, "Studio (2)", "Review");
    await user.click(screen.getByRole("button", { name: "Approve node" }));
    expect(lastGrant(engine)).toEqual([9, 7, undefined]);
    await closeDialog(user);

    const details = within(await openDialog(user, "Studio (1)", "Details"));
    await user.click(details.getByRole("button", { name: "Withdraw" }));
    await user.click(screen.getByRole("button", { name: "Withdraw scopes" }));
    expect(lastGrant(engine)).toEqual([2, 0, undefined]);

    // The confirmation gives way to Revoke once the engine reports it.
    rerender(
      <NodesPage
        engine={{
          ...engine,
          nodes: engine.nodes.map((node) =>
            node.id === 2 ? { ...node, scopes: 0 } : node,
          ),
        }}
      />,
    );
    expect(dialogOf("Studio (1)", "Details")).toBeVisible();
    await user.click(details.getByRole("button", { name: "Revoke" }));
    await user.click(
      within(
        screen.getByRole("dialog", { name: "Revoke Studio (1)?" }),
      ).getByRole("button", { name: "Revoke" }),
    );
    expect(engine.revoke).toHaveBeenCalledExactlyOnceWith(2);
  });

  it("never shows a node's ID, also without a name", async () => {
    const user = userEvent.setup();
    render(
      <NodesPage
        engine={fakeEngine(
          [
            { id: 90817, scopes: 7, online: true },
            { id: 90818, scopes: 0, online: true },
          ],
          { renameNode: vi.fn(() => Promise.resolve(true)) },
        )}
      />,
    );
    expect(row("Unnamed node (2)")).toHaveTextContent("Pending approval");
    const details = within(
      await openDialog(user, "Unnamed node (1)", "Details"),
    );
    expect(details.getByRole("textbox", { name: "Node name" })).toBeVisible();
    // Neither in the text nor in a label or placeholder.
    expect(document.body.innerHTML).not.toMatch(/9081[78]/);

    await user.click(details.getByRole("button", { name: "Withdraw" }));
    expect(document.body.innerHTML).not.toMatch(/9081[78]/);
    await user.click(screen.getByRole("button", { name: "Cancel" }));

    await user.click(details.getByRole("button", { name: "Revoke" }));
    expect(
      screen.getByRole("dialog", { name: "Revoke Unnamed node (1)?" }),
    ).toBeVisible();
    expect(document.body.innerHTML).not.toMatch(/9081[78]/);
  });

  it("keeps grants and removal in their own dialogs", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine(
      [
        { id: 3, scopes: 7, online: true, name: "Studio", bot_ids: null },
        { id: 4, scopes: 0, online: true, name: "Attic", bot_ids: null },
      ],
      { renameNode: vi.fn(() => Promise.resolve(true)) },
    );
    render(<NodesPage engine={engine} />);
    const expectPlainList = () => {
      const list = within(listBehind());
      for (const role of ["checkbox", "textbox"]) {
        expect(list.queryByRole(role, { hidden: true })).toBeNull();
      }
    };
    expectPlainList();

    const removals = (dialog: HTMLElement) =>
      within(dialog)
        .queryAllByRole("button", { name: /^(Withdraw|Revoke)/ })
        .map((button) => button.textContent)
        .sort();
    for (const [name, view, offered] of [
      ["Studio", "Details", ["Revoke", "Withdraw"]],
      ["Studio", "Edit access", []],
      // Nothing is granted yet, so there is nothing to withdraw.
      ["Attic", "Details", ["Revoke"]],
      ["Attic", "Review", []],
    ] as const) {
      const dialog = await openDialog(user, name, view);
      expect(screen.getAllByRole("dialog", { hidden: true })).toEqual([dialog]);
      expect(removals(dialog)).toEqual(offered);
      // Each does its own part: facts and removal, or scopes and bots.
      const role = view === "Details" ? "textbox" : "checkbox";
      const other = view === "Details" ? "checkbox" : "textbox";
      expect(within(dialog).queryAllByRole(role)).not.toEqual([]);
      expect(within(dialog).queryAllByRole(other)).toEqual([]);
      expectPlainList();
      await closeDialog(user);
    }
    expect(engine.grant).not.toHaveBeenCalled();
    expect(engine.revoke).not.toHaveBeenCalled();
  });

  it("gives an unsaved name the first Escape and the dialog the next", async () => {
    const user = userEvent.setup();
    const renameNode = vi.fn(() => Promise.resolve(true));
    render(
      <NodesPage
        engine={fakeEngine(
          [{ id: 3, scopes: 7, online: true, name: "Studio" }],
          { renameNode },
        )}
      />,
    );
    const details = within(await openDialog(user, "Studio", "Details"));
    const field = details.getByRole("textbox", { name: "Node name" });
    await user.type(field, " two{Escape}");
    expect(field).toHaveValue("Studio");
    expect(dialogOf("Studio", "Details")).toBeVisible();
    await user.keyboard("{Escape}");
    await listShown();
    expect(renameNode).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(opener("Studio", "Details")).toHaveFocus();
    });
  });

  it("saves an edited name on Close and keeps a refused one with its reason", async () => {
    const user = userEvent.setup();
    let answer: (saved: boolean) => void = () => undefined;
    const renameNode = vi.fn<NonNullable<NodesEngine["renameNode"]>>(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );
    render(
      <NodesPage
        engine={fakeEngine(
          [{ id: 3, scopes: 7, online: true, name: "Studio" }],
          { renameNode },
        )}
      />,
    );
    const nameField = () => screen.getByRole("textbox", { name: "Node name" });
    await openDialog(user, "Studio", "Details");
    await user.type(nameField(), " two");
    await closeDialog(user);
    expect(renameNode).toHaveBeenCalledExactlyOnceWith(
      3,
      "Studio two",
      expect.any(Function),
    );
    await act(async () => {
      // Nobody sees it here, so the engine shows it.
      expect(renameNode.mock.lastCall?.[2]?.(MESSAGES.requestFailed)).toBe(
        false,
      );
      answer(false);
      await Promise.resolve();
    });

    const details = within(await openDialog(user, "Studio", "Details"));
    expect(nameField()).toHaveValue("Studio two");
    expect(details.getByRole("alert")).toHaveTextContent(
      MESSAGES.requestFailed,
    );
    await user.type(nameField(), "{Escape}");
    expect(nameField()).toHaveValue("Studio");
    expect(details.queryByRole("alert")).not.toBeInTheDocument();
    expect(dialogOf("Studio", "Details")).toBeVisible();
    expect(renameNode).toHaveBeenCalledTimes(1);
  });

  it("shows the paired device's facts in the details", async () => {
    const user = userEvent.setup();
    const renameNode = vi.fn(() => Promise.resolve(true));
    render(
      <NodesPage
        engine={fakeEngine(
          [
            { id: 4, scopes: 7, online: true, hostname: "studio.example" },
            { id: 5, scopes: 7, online: false },
          ],
          {
            renameNode,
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
    expect(row("studio.example")).toHaveTextContent("Online");
    expect(screen.queryByText("192.0.2.4")).not.toBeInTheDocument();
    const seen = await openDialog(user, "studio.example", "Details");
    expect(within(seen).getByText("Online")).toBeVisible();
    expect(within(seen).getByText("192.0.2.4")).toBeVisible();
    for (const time of [CONNECTED, PAIRED]) {
      expect(
        seen.querySelector(`time[datetime="${new Date(time).toISOString()}"]`),
      ).toBeInTheDocument();
    }
    await user.type(
      within(seen).getByRole("textbox", { name: "Node name" }),
      "Studio{Enter}",
    );
    expect(renameNode).toHaveBeenCalledExactlyOnceWith(
      4,
      "Studio",
      expect.any(Function),
    );

    // Never connected: the address is where it paired from.
    await closeDialog(user);
    const quiet = await openDialog(user, "Unnamed node", "Details");
    expect(within(quiet).getByText("Paired from")).toBeVisible();
    expect(within(quiet).getByText("No connection recorded")).toBeVisible();
  });

  it("revokes only after confirming and keeps focus when the row leaves", async () => {
    const user = userEvent.setup();
    const nodes = [
      { id: 3, scopes: 7, online: true, name: "Studio" },
      { id: 4, scopes: 0, online: true, name: "Attic" },
    ];
    const engine = fakeEngine(nodes);
    const { rerender } = render(<NodesPage engine={engine} />);
    await openDialog(user, "Attic", "Details");
    const revoke = screen.getByRole("button", { name: "Revoke" });

    await user.click(revoke);
    await user.click(
      within(screen.getByRole("dialog", { name: "Revoke Attic?" })).getByRole(
        "button",
        { name: "Cancel" },
      ),
    );
    expect(engine.revoke).not.toHaveBeenCalled();
    // Only the question closes, not the details it was asked from.
    expect(dialogOf("Attic", "Details")).toBeVisible();
    await waitFor(() => {
      expect(revoke).toHaveFocus();
    });

    await user.click(revoke);
    await user.click(
      within(screen.getByRole("dialog", { name: "Revoke Attic?" })).getByRole(
        "button",
        { name: "Revoke" },
      ),
    );
    expect(engine.revoke).toHaveBeenCalledExactlyOnceWith(4);
    await waitFor(() => {
      expect(revoke).toHaveFocus();
    });

    rerender(
      <NodesPage
        engine={{
          ...engine,
          nodes: nodes.slice(0, 1),
          devices: engine.devices.filter(({ id }) => id !== 4),
        }}
      />,
    );
    await listShown();
    expect(
      screen.queryByRole("group", { name: "Attic" }),
    ).not.toBeInTheDocument();
    await waitFor(() => {
      expect(document.body).not.toHaveFocus();
      expect(document.activeElement).toContainElement(
        screen.getByRole("list", { name: "Connected computers" }),
      );
    });
  });

  it("tells a refused revoke in the details it was asked from", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([
      { id: 3, scopes: 7, online: true, name: "Studio" },
    ]);
    const { rerender } = render(<NodesPage engine={engine} />);
    await openDialog(user, "Studio", "Details");
    rerender(
      <NodesPage engine={{ ...engine, error: MESSAGES.requestFailed }} />,
    );
    // The page's own notice is out of reach behind the dialog.
    expect(
      within(dialogOf("Studio", "Details")).getByRole("alert"),
    ).toHaveTextContent(MESSAGES.requestFailed);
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
    expect(screen.getByText(/^No nodes yet/)).toBeVisible();
    expect(screen.getByRole("button", { name: "Add node" })).toBeEnabled();

    rerender(
      <NodesPage engine={fakeEngine([], { error: MESSAGES.forbidden })} />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.forbidden);
  });
});
