import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Device } from "../connection";
import { DevicesList } from "./DevicesList";

const PAIRED = Date.UTC(2026, 11, 1, 9, 30);
const CONNECTED = Date.UTC(2026, 11, 19, 14, 5);
const LONG_IPV6 = "2001:db8:85a3:1234:5678:8a2e:370:7334";

function device(fields: Partial<Device> & Pick<Device, "id">): Device {
  return {
    kind: "device",
    paired_at: PAIRED,
    last_ip: null,
    client: null,
    last_connected_at: null,
    ...fields,
  };
}

/** The rows of the named list, which must hold `count` of them. */
function rows(name: string, count: number): HTMLElement[] {
  const items = within(screen.getByRole("list", { name })).getAllByRole(
    "listitem",
  );
  expect(items).toHaveLength(count);
  return items;
}

/** The `<time>` in `scope` for `time`, so tests need no locale's format. */
function timeIn(scope: HTMLElement, time: number): Element | null {
  return scope.querySelector(
    `time[datetime="${new Date(time).toISOString()}"]`,
  );
}

/**
 * The value `scope` shows beside the detail labelled exactly `label`, so
 * tests read which fact a value states rather than a sentence around it.
 */
function detail(scope: HTMLElement, label: string): HTMLElement {
  const value = within(scope).getByText(label, {
    exact: true,
  }).nextElementSibling;
  if (!(value instanceof HTMLElement)) {
    throw new Error(`No value beside ${label}`);
  }
  return value;
}

/** Whether `scope` shows a detail labelled exactly `label`. */
function hasDetail(scope: HTMLElement, label: string): boolean {
  return within(scope).queryByText(label, { exact: true }) !== null;
}

/** Row `index` of `items`, which must exist. */
function nth(items: readonly HTMLElement[], index: number): HTMLElement {
  const item = items[index];
  if (item === undefined) throw new Error(`No row ${String(index)}`);
  return item;
}

/** A row's disclosure, whose name starts with what the device is called. */
function header(scope: HTMLElement, name: string): HTMLElement {
  return within(scope).getByRole("button", {
    name: (accessible) => accessible.startsWith(name),
  });
}

function renderList(
  devices: readonly Device[],
  { currentId = 7, disabled = false } = {},
) {
  const onRevoke = vi.fn<(id: number) => void>();
  render(
    <DevicesList
      devices={devices}
      currentId={currentId}
      onRevoke={onRevoke}
      disabled={disabled}
    />,
  );
  return onRevoke;
}

describe("DevicesList", () => {
  it("lists this device first, then the others in the engine's order", () => {
    renderList([
      device({ id: 3 }),
      // The nodes have a list of their own.
      device({ id: 5, kind: "node", name: "Studio" }),
      device({ id: 4, client: "Firefox on Linux" }),
      device({ id: 7, client: "Chrome on macOS" }),
    ]);

    const listed = rows("Paired devices", 3);
    const mine = nth(listed, 0);
    const unnamed = nth(listed, 1);
    const other = nth(listed, 2);
    expect(header(mine, "Chrome on macOS")).toHaveAccessibleName(
      /^Chrome on macOS\b.*This device/,
    );
    expect(within(mine).getByText("Chrome on macOS")).toBeVisible();
    expect(within(mine).getByText("This device")).toBeVisible();

    expect(header(unnamed, "Unnamed device")).toHaveAccessibleName(
      /^Unnamed device No connection recorded$/,
    );
    expect(screen.queryByText("Studio")).not.toBeInTheDocument();

    expect(header(other, "Firefox on Linux")).not.toHaveAccessibleName(
      /This device/,
    );
    expect(within(other).getByText("Firefox on Linux")).toBeVisible();
    expect(screen.getAllByText("This device")).toHaveLength(1);

    // Collapsed, with nothing to revoke until a device is opened.
    for (const row of listed) {
      expect(within(row).getByRole("button")).toHaveAttribute(
        "aria-expanded",
        "false",
      );
    }
    expect(
      screen.queryByRole("button", { name: /^Revoke/ }),
    ).not.toBeInTheDocument();
    expect(hasDetail(other, "Paired")).toBe(false);
  });

  it("tells devices of the same name apart without their IDs", async () => {
    const user = userEvent.setup();
    const onRevoke = renderList(
      [
        device({ id: 4101, client: "Chrome on macOS" }),
        device({
          id: 4102,
          client: "Chrome on macOS",
          paired_at: PAIRED + 86_400_000,
        }),
        device({ id: 4103 }),
      ],
      { currentId: 4102 },
    );
    const listed = rows("Paired devices", 3);
    expect(header(nth(listed, 0), "Chrome on macOS (2)")).toHaveAccessibleName(
      /This device/,
    );
    const other = nth(listed, 1);
    await user.click(header(other, "Chrome on macOS (1)"));
    await user.click(
      within(other).getByRole("button", { name: "Revoke Chrome on macOS (1)" }),
    );
    const confirm = screen.getByRole("dialog", {
      name: "Revoke Chrome on macOS (1)?",
    });
    expect(timeIn(detail(confirm, "Paired"), PAIRED)).toBeVisible();
    expect(document.body).not.toHaveTextContent(/410\d/);
    await user.click(within(confirm).getByRole("button", { name: "Revoke" }));
    expect(onRevoke).toHaveBeenCalledExactlyOnceWith(4101);
  });

  it("tells the last connection apart from the pairing address", () => {
    renderList([
      device({
        id: 7,
        client: "Safari on iPhone",
        last_ip: LONG_IPV6,
        last_connected_at: CONNECTED,
      }),
      device({ id: 8, client: "Edge on Windows", last_ip: "198.51.100.23" }),
      device({ id: 9 }),
    ]);
    const listed = rows("Paired devices", 3);
    const connected = nth(listed, 0);
    const pairedOnly = nth(listed, 1);
    const legacy = nth(listed, 2);

    // The whole address stays in one piece, however long, beside when the
    // device last connected, both in the name of the row's button.
    expect(within(connected).getByText(LONG_IPV6)).toBeVisible();
    expect(timeIn(connected, CONNECTED)).toBeInTheDocument();
    expect(
      within(connected).getByRole("img", { name: "Last connected" }),
    ).toBeInTheDocument();
    expect(header(connected, "Safari on iPhone")).toHaveAccessibleName(
      new RegExp(`^Safari on iPhone\\b.*${LONG_IPV6}.*Last connected`),
    );
    expect(hasDetail(connected, "Paired from")).toBe(false);

    // Never connected since pairing: the address is where it paired from.
    expect(detail(pairedOnly, "Paired from")).toHaveTextContent(
      /^198\.51\.100\.23$/,
    );
    expect(header(pairedOnly, "Edge on Windows")).toHaveAccessibleName(
      /^Edge on Windows\b.*Paired from 198\.51\.100\.23/,
    );
    expect(
      within(pairedOnly).queryByRole("img", { name: "Last connected" }),
    ).not.toBeInTheDocument();
    expect(pairedOnly.querySelector("time")).toBeNull();

    // Paired before the engine kept addresses: nothing is made up.
    expect(within(legacy).getByText("No connection recorded")).toBeVisible();
    expect(within(legacy).getByText("Unnamed device")).toBeVisible();
    expect(legacy.querySelector("time")).toBeNull();
    expect(hasDetail(legacy, "Paired from")).toBe(false);
  });

  it("opens one device's details at a time, by click or keyboard", async () => {
    const user = userEvent.setup();
    renderList([
      device({
        id: 7,
        client: "Chrome on macOS",
        last_ip: "192.0.2.7",
        last_connected_at: CONNECTED,
      }),
      device({
        id: 8,
        client: "Firefox on Linux",
        last_ip: "198.51.100.8",
      }),
      device({ id: 9 }),
    ]);
    const listed = rows("Paired devices", 3);
    const mine = nth(listed, 0);
    const quiet = nth(listed, 1);
    const legacy = nth(listed, 2);

    const own = header(mine, "Chrome on macOS");
    await user.click(own);
    expect(own).toHaveAttribute("aria-expanded", "true");
    expect(
      timeIn(detail(mine, "Last connected"), CONNECTED),
    ).toBeInTheDocument();
    expect(timeIn(detail(mine, "Paired"), PAIRED)).toBeInTheDocument();
    // The address is not repeated below the line that shows it.
    expect(within(mine).getAllByText("192.0.2.7")).toHaveLength(1);
    expect(
      within(mine).getByRole("button", { name: "Revoke Chrome on macOS" }),
    ).toBeEnabled();

    // Opening another closes the first.
    const quietHeader = header(quiet, "Firefox on Linux");
    quietHeader.focus();
    await user.keyboard("{Enter}");
    expect(quietHeader).toHaveAttribute("aria-expanded", "true");
    expect(own).toHaveAttribute("aria-expanded", "false");
    expect(hasDetail(mine, "Paired")).toBe(false);
    expect(
      screen.queryByRole("button", { name: "Revoke Chrome on macOS" }),
    ).not.toBeInTheDocument();
    // Never connected: no connection time.
    expect(timeIn(detail(quiet, "Paired"), PAIRED)).toBeInTheDocument();
    expect(hasDetail(quiet, "Last connected")).toBe(false);
    expect(
      within(quiet).getByRole("button", { name: "Revoke Firefox on Linux" }),
    ).toBeVisible();

    await user.keyboard(" ");
    expect(quietHeader).toHaveAttribute("aria-expanded", "false");
    expect(
      screen.queryByRole("button", { name: /^Revoke/ }),
    ).not.toBeInTheDocument();

    const legacyHeader = header(legacy, "Unnamed device");
    await user.click(legacyHeader);
    expect(timeIn(detail(legacy, "Paired"), PAIRED)).toBeInTheDocument();
    expect(hasDetail(legacy, "Last connected")).toBe(false);
    await user.click(legacyHeader);
    expect(legacyHeader).toHaveAttribute("aria-expanded", "false");
  });

  it("names the target in the confirmation and revokes only on confirm", async () => {
    const user = userEvent.setup();
    const onRevoke = renderList([
      device({ id: 7, client: "Chrome on macOS" }),
      device({
        id: 8,
        client: "Firefox on Linux",
        last_ip: "192.0.2.44",
        last_connected_at: CONNECTED,
      }),
    ]);

    await user.click(header(screen.getByRole("list"), "Firefox on Linux"));
    const firefox = screen.getByRole("button", {
      name: "Revoke Firefox on Linux",
    });
    await user.click(firefox);
    const confirm = screen.getByRole("dialog", {
      name: "Revoke Firefox on Linux?",
    });
    expect(within(confirm).getByText("192.0.2.44")).toBeVisible();
    expect(timeIn(confirm, CONNECTED)).toBeInTheDocument();
    expect(confirm).not.toHaveTextContent("This device");
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    expect(onRevoke).not.toHaveBeenCalled();
    // Cancelling returns focus to the button that asked.
    await waitFor(() => {
      expect(firefox).toHaveFocus();
    });

    await user.click(header(screen.getByRole("list"), "Chrome on macOS"));
    await user.click(
      screen.getByRole("button", { name: "Revoke Chrome on macOS" }),
    );
    const own = screen.getByRole("dialog", { name: "Revoke Chrome on macOS?" });
    expect(within(own).getByText("This device")).toBeVisible();
    expect(within(own).getByText("No connection recorded")).toBeVisible();
    await user.click(within(own).getByRole("button", { name: "Revoke" }));
    expect(onRevoke).toHaveBeenCalledExactlyOnceWith(7);
  });

  it("names the linked node that goes with a revoked device", async () => {
    const user = userEvent.setup();
    const onRevoke = renderList([
      device({ id: 7, client: "Safari on iPhone" }),
      device({ id: 4108, client: "Safari on macOS" }),
      device({
        id: 4109,
        kind: "node",
        name: "MacBook",
        linked_device_id: 4108,
      }),
    ]);
    const list = screen.getByRole("list", { name: "Paired devices" });

    await user.click(header(list, "Safari on macOS"));
    expect(
      screen.getByRole("button", { name: "Open node MacBook" }),
    ).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Revoke Safari on macOS" }),
    );
    const both = screen.getByRole("dialog", {
      name: "Revoke Safari on macOS?",
    });
    expect(both).toHaveAccessibleDescription(/node MacBook .*removed too/);
    await user.click(within(both).getByRole("button", { name: "Revoke" }));
    // The engine removes the node itself.
    expect(onRevoke).toHaveBeenCalledExactlyOnceWith(4108);
    expect(document.body).not.toHaveTextContent(/410\d/);
  });

  it("keeps focus in the list when the revoked row leaves", async () => {
    const user = userEvent.setup();
    const listed = [
      device({ id: 7, client: "Chrome on macOS" }),
      device({ id: 8, client: "Firefox on Linux" }),
      device({ id: 9 }),
    ];
    const onRevoke = vi.fn<(id: number) => void>();
    const { rerender } = render(
      <DevicesList
        devices={listed}
        currentId={7}
        onRevoke={onRevoke}
        disabled={false}
      />,
    );
    const list = screen.getByRole("list", { name: "Paired devices" });

    await user.click(header(list, "Firefox on Linux"));
    const firefox = screen.getByRole("button", {
      name: "Revoke Firefox on Linux",
    });
    await user.click(firefox);
    const confirm = screen.getByRole("dialog", {
      name: "Revoke Firefox on Linux?",
    });
    await user.click(within(confirm).getByRole("button", { name: "Revoke" }));
    expect(onRevoke).toHaveBeenCalledExactlyOnceWith(8);
    // Not applied locally: the row stays until the engine drops it, and
    // the confirmation hands focus back to its Revoke button.
    rows("Paired devices", 3);
    await waitFor(() => {
      expect(firefox).toHaveFocus();
    });

    rerender(
      <DevicesList
        devices={listed.filter((entry) => entry.id !== 8)}
        currentId={7}
        onRevoke={onRevoke}
        disabled={false}
      />,
    );
    rows("Paired devices", 2);
    expect(list).toHaveFocus();

    // Focus the user moved elsewhere stays where it is.
    await user.click(header(list, "Unnamed device"));
    const last = screen.getByRole("button", { name: "Revoke Unnamed device" });
    await user.click(last);
    await user.click(
      within(
        screen.getByRole("dialog", { name: "Revoke Unnamed device?" }),
      ).getByRole("button", { name: "Revoke" }),
    );
    await waitFor(() => {
      expect(last).toHaveFocus();
    });
    const own = header(list, "Chrome on macOS");
    own.focus();
    rerender(
      <DevicesList
        devices={listed.slice(0, 1)}
        currentId={7}
        onRevoke={onRevoke}
        disabled={false}
      />,
    );
    expect(own).toHaveFocus();
  });

  it("drops the confirmation with the details on Back, and keeps it out of the address", async () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    window.history.replaceState(null, "", "/settings/devices");
    const user = userEvent.setup();
    const onRevoke = renderList([
      device({ id: 7, client: "Chrome on macOS" }),
      device({ id: 8, client: "Firefox on Linux" }),
    ]);
    const firefox = header(screen.getByRole("list"), "Firefox on Linux");
    await user.click(firefox);
    await user.click(
      screen.getByRole("button", { name: "Revoke Firefox on Linux" }),
    );
    expect(screen.getByRole("dialog")).toBeVisible();
    expect(window.location.pathname).toBe("/settings/devices/8");

    window.history.back();
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(firefox).toHaveAttribute("aria-expanded", "false");
    window.history.forward();
    await waitFor(() => {
      expect(firefox).toHaveAttribute("aria-expanded", "true");
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(onRevoke).not.toHaveBeenCalled();
  });

  it("leaves the address of a device only once a current list lacks it", () => {
    window.history.replaceState(null, "", "/settings/devices/8");
    const list = (devices: readonly Device[], disabled: boolean) => (
      <DevicesList
        devices={devices}
        currentId={7}
        onRevoke={vi.fn()}
        disabled={disabled}
      />
    );
    const { rerender } = render(list([], false));
    rerender(list([device({ id: 7 })], true));
    expect(window.location.pathname).toBe("/settings/devices/8");
    rerender(list([device({ id: 7 })], false));
    expect(window.location.pathname).toBe("/settings/devices");
  });

  it("shows loading and disables revoking while busy", async () => {
    const user = userEvent.setup();
    const { unmount } = render(
      <DevicesList
        devices={[]}
        currentId={null}
        onRevoke={vi.fn()}
        disabled={false}
      />,
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      "The device list is loading.",
    );
    expect(screen.queryByRole("list")).not.toBeInTheDocument();
    unmount();

    renderList([device({ id: 7 })], { disabled: true });
    const list = screen.getByRole("list", { name: "Paired devices" });
    // Details still open while busy; only revoking waits.
    await user.click(header(list, "Unnamed device"));
    expect(
      screen.getByRole("button", { name: "Revoke Unnamed device" }),
    ).toBeDisabled();
  });
});
