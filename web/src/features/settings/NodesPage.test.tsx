import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Device, NodeInfo } from "../connection";
import { MESSAGES } from "../connection/client";
import { NodesPage, type NodesEngine } from "./NodesPage";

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
    grant: vi.fn(),
    revoke: vi.fn(),
    ...overrides,
  };
}

function row(name: string): HTMLElement {
  return screen.getByRole("group", { name });
}

/** The scopes `node` shows as granted. */
function allowedScopes(node: HTMLElement): string[] {
  const group = within(node).getByRole("group", { name: "Allowed scopes" });
  return ["Shell", "Files", "Screen", "Browser"].filter(
    (scope) => within(group).queryByText(scope) !== null,
  );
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
    for (const name of ["Shell", "Files", "Screen"]) {
      expect(within(node).getByRole("checkbox", { name })).toBeChecked();
    }

    await user.click(within(node).getByRole("checkbox", { name: "Files" }));
    await user.click(
      within(node).getByRole("button", { name: "Approve node" }),
    );
    expect(engine.grant).toHaveBeenCalledExactlyOnceWith(7, 5);
    // Not applied locally: it stays pending until the engine reports it.
    expect(node).toHaveTextContent("Pending approval");

    rerender(
      <NodesPage engine={{ ...engine, nodes: [{ ...pending, scopes: 5 }] }} />,
    );
    const approved = row("Studio");
    expect(approved).toHaveTextContent("Approved");
    expect(allowedScopes(approved)).toEqual(["Shell", "Screen"]);
    // The approve button is gone; its focus stays in the row.
    expect(approved).toContainElement(document.activeElement as HTMLElement);
  });

  it("grants Browser only when the user chooses it", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([
      { id: 7, scopes: 0, effective: 0, online: true, name: "Studio" },
      // Listed by an engine from before the Browser scope.
      { id: 8, scopes: 0, online: true, name: "Attic" },
    ]);
    render(<NodesPage engine={engine} />);
    expect(
      within(row("Attic")).queryByRole("checkbox", { name: "Browser" }),
    ).not.toBeInTheDocument();

    const node = row("Studio");
    const browser = within(node).getByRole("checkbox", { name: "Browser" });
    expect(browser).not.toBeChecked();
    const approve = within(node).getByRole("button", { name: "Approve node" });
    await user.click(approve);
    expect(engine.grant).toHaveBeenLastCalledWith(7, 7);

    for (const name of ["Shell", "Files", "Screen", "Browser"]) {
      await user.click(within(node).getByRole("checkbox", { name }));
    }
    await user.click(approve);
    expect(engine.grant).toHaveBeenLastCalledWith(7, 8);
  });

  it("does not approve a node with no scope chosen", async () => {
    const user = userEvent.setup();
    render(
      <NodesPage engine={fakeEngine([{ id: 2, scopes: 0, online: false }])} />,
    );
    const node = row("Unnamed node");
    expect(node).toHaveTextContent("Offline");
    for (const name of ["Shell", "Files", "Screen"]) {
      await user.click(within(node).getByRole("checkbox", { name }));
    }
    expect(
      within(node).getByRole("button", { name: "Approve node" }),
    ).toBeDisabled();
  });

  it("edits and withdraws the scopes of an approved node", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([{ id: 3, scopes: 7, online: true }]);
    render(<NodesPage engine={engine} />);
    const node = row("Unnamed node");

    await user.click(within(node).getByRole("button", { name: "Edit scopes" }));
    await user.click(within(node).getByRole("checkbox", { name: "Screen" }));
    await user.click(within(node).getByRole("button", { name: "Save scopes" }));
    expect(engine.grant).toHaveBeenLastCalledWith(3, 3);
    expect(
      within(node).getByRole("button", { name: "Edit scopes" }),
    ).toHaveFocus();

    await user.click(within(node).getByRole("button", { name: "Details" }));
    await user.click(within(node).getByRole("button", { name: "Withdraw" }));
    expect(engine.grant).toHaveBeenCalledTimes(1);
    await user.click(within(node).getByRole("button", { name: "Cancel" }));
    expect(engine.grant).toHaveBeenCalledTimes(1);
    const withdraw = within(node).getByRole("button", { name: "Withdraw" });
    expect(withdraw).toHaveFocus();
    await user.click(withdraw);
    await user.click(
      within(node).getByRole("button", { name: "Withdraw scopes" }),
    );
    expect(engine.grant).toHaveBeenLastCalledWith(3, 0);
  });

  it("drops an open form when another device changes the grant", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine([{ id: 3, scopes: 7, online: true }]);
    const { rerender } = render(<NodesPage engine={engine} />);
    await user.click(screen.getByRole("button", { name: "Edit scopes" }));
    await user.click(screen.getByRole("checkbox", { name: "Files" }));

    rerender(
      <NodesPage
        engine={{ ...engine, nodes: [{ id: 3, scopes: 4, online: true }] }}
      />,
    );
    expect(allowedScopes(row("Unnamed node"))).toEqual(["Screen"]);
    await user.click(screen.getByRole("button", { name: "Edit scopes" }));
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
          { status: "offline", error: MESSAGES.unreachable },
        )}
      />,
    );
    for (const name of ["Attic", "Studio"]) {
      await user.click(
        within(row(name)).getByRole("button", { name: "Details" }),
      );
    }
    for (const name of [
      "Add node",
      "Approve node",
      "Edit scopes",
      "Withdraw",
    ]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
    for (const name of ["Attic", "Studio"]) {
      expect(
        within(row(name)).getByRole("button", { name: "Revoke" }),
      ).toBeDisabled();
    }
    // The lost connection has its own notice; it is no failure of this page.
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    // Its last known state may be stale by now, so it is not repeated.
    expect(within(row("Studio")).queryByText("Online")).not.toBeInTheDocument();
    expect(
      within(row("Studio")).getByText("Unknown while the engine is offline"),
    ).toBeVisible();
  });
});

describe("node list", () => {
  it("puts pending nodes first and acts on the right one of equal names", async () => {
    // Numbered in the engine's order, so approving one renames neither.
    const user = userEvent.setup();
    const engine = fakeEngine([
      { id: 2, scopes: 7, online: true, name: "Studio" },
      { id: 3, scopes: 7, online: true, hostname: "studio.example" },
      { id: 9, scopes: 0, online: true, name: "Studio" },
    ]);
    render(<NodesPage engine={engine} />);
    const [pending, approved, other] = within(
      screen.getByRole("list", { name: "Nodes" }),
    ).getAllByRole("listitem") as [HTMLElement, HTMLElement, HTMLElement];
    for (const [item, name] of [
      [pending, "Studio (2)"],
      [approved, "Studio (1)"],
      [other, "studio.example"],
    ] as const) {
      expect(within(item).getByRole("group", { name })).toBeVisible();
    }

    await user.click(
      within(pending).getByRole("button", { name: "Approve node" }),
    );
    expect(engine.grant).toHaveBeenLastCalledWith(9, 7);

    await user.click(within(approved).getByRole("button", { name: "Details" }));
    await user.click(
      within(approved).getByRole("button", { name: "Withdraw" }),
    );
    await user.click(
      within(approved).getByRole("button", { name: "Withdraw scopes" }),
    );
    expect(engine.grant).toHaveBeenLastCalledWith(2, 0);

    await user.click(within(approved).getByRole("button", { name: "Revoke" }));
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
    const node = row("Unnamed node (1)");
    expect(row("Unnamed node (2)")).toHaveTextContent("Pending approval");
    await user.click(within(node).getByRole("button", { name: "Details" }));
    expect(
      within(node).getByRole("textbox", { name: "Node name" }),
    ).toBeVisible();
    // Neither in the text nor in a label or placeholder.
    expect(document.body.innerHTML).not.toMatch(/9081[78]/);

    await user.click(within(node).getByRole("button", { name: "Withdraw" }));
    expect(document.body.innerHTML).not.toMatch(/9081[78]/);
    await user.click(within(node).getByRole("button", { name: "Cancel" }));

    await user.click(within(node).getByRole("button", { name: "Revoke" }));
    expect(
      screen.getByRole("dialog", { name: "Revoke Unnamed node (1)?" }),
    ).toBeVisible();
    expect(document.body.innerHTML).not.toMatch(/9081[78]/);
  });

  it("offers Withdraw and Revoke only while the details are open", async () => {
    const user = userEvent.setup();
    render(
      <NodesPage
        engine={fakeEngine([
          { id: 3, scopes: 7, online: true, name: "Studio" },
          { id: 4, scopes: 0, online: true, name: "Attic" },
        ])}
      />,
    );
    const removals = (node: HTMLElement) =>
      within(node)
        .queryAllByRole("button", { name: /^(Withdraw|Revoke)/ })
        .map((button) => button.textContent)
        .sort();
    for (const [name, offered] of [
      ["Studio", ["Revoke", "Withdraw"]],
      // Nothing is granted yet, so there is nothing to withdraw.
      ["Attic", ["Revoke"]],
    ] as const) {
      const node = row(name);
      const details = within(node).getByRole("button", { name: "Details" });
      expect(details).toHaveAttribute("aria-expanded", "false");
      expect(removals(node)).toEqual([]);
      await user.click(details);
      expect(details).toHaveAttribute("aria-expanded", "true");
      expect(removals(node)).toEqual(offered);
      await user.click(details);
      expect(removals(node)).toEqual([]);
    }

    // Closing the details also drops an open withdraw confirmation.
    const node = row("Studio");
    const details = within(node).getByRole("button", { name: "Details" });
    await user.click(details);
    await user.click(within(node).getByRole("button", { name: "Withdraw" }));
    await user.click(details);
    expect(removals(node)).toEqual([]);
    await user.click(details);
    expect(removals(node)).toEqual(["Revoke", "Withdraw"]);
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
    const seen = row("studio.example");
    expect(within(seen).queryByText("Online")).not.toBeInTheDocument();
    await user.click(within(seen).getByRole("button", { name: "Details" }));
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
    const quiet = row("Unnamed node");
    await user.click(within(quiet).getByRole("button", { name: "Details" }));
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
    await user.click(
      within(row("Attic")).getByRole("button", { name: "Details" }),
    );
    const revoke = screen.getByRole("button", { name: "Revoke" });

    await user.click(revoke);
    await user.click(
      within(screen.getByRole("dialog", { name: "Revoke Attic?" })).getByRole(
        "button",
        { name: "Cancel" },
      ),
    );
    expect(engine.revoke).not.toHaveBeenCalled();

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

    rerender(<NodesPage engine={{ ...engine, nodes: nodes.slice(0, 1) }} />);
    expect(
      screen.queryByRole("group", { name: "Attic" }),
    ).not.toBeInTheDocument();
    expect(document.activeElement).toContainElement(
      screen.getByRole("list", { name: "Nodes" }),
    );
    expect(document.body).not.toHaveFocus();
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
