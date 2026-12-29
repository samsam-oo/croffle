import { invoke } from "@tauri-apps/api/core";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { Computer } from "./computer";
import type { ScreenStatus } from "./macScreen";
import { ThisComputer } from "./ThisComputer";

vi.mock(import("@tauri-apps/api/core"), async (importOriginal) => ({
  ...(await importOriginal()),
  invoke: vi.fn(),
}));

const root = document.documentElement;

const FRESH: Computer = {
  origin: "https://engine.example.com",
  state: "off",
  home_available: true,
  needs_review: false,
  bots: [{ id: 1, name: "Helper" }],
  bot_ids: null,
  scopes: 31,
  granted_scopes: 0,
  effective_scopes: null,
  node_id: null,
  problem: null,
};
const RUNNING: Computer = {
  ...FRESH,
  state: "ready",
  can_apply: true,
  granted_scopes: 31,
  effective_scopes: 31,
  node_id: 8,
};
const READY: ScreenStatus = {
  recording: true,
  accessibility: true,
  driver: "ready",
};

/** The Mac app: what macOS allows now, and what it does when asked. */
const mac = {
  info: vi.fn<() => Promise<Computer>>(),
  status: vi.fn<() => Promise<ScreenStatus>>(),
  open: vi.fn<(action: string) => Promise<ScreenStatus>>(),
  run: vi.fn<(command: string, args: unknown) => Promise<void>>(),
};

/** Opens the panel for a node the app describes as `info`. */
function open(info: Computer) {
  mac.info.mockResolvedValue(info);
  root.dataset["croffleNode"] = info.state;
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === "computer_info") return mac.info();
    if (command !== "computer_screen_setup") return mac.run(command, args);
    const { action } = args as { readonly action: string };
    return action === "status" ? mac.status() : mac.open(action);
  });
  render(<ThisComputer />);
  return within(screen.getByRole("region", { name: "This computer" }));
}

async function openSetup(user = userEvent.setup()) {
  const panel = open(FRESH);
  await user.click(await panel.findByRole("button", { name: "Set up node" }));
  return panel;
}

/** The row of the setup called `name`, once the app answered. */
async function row(name: string) {
  const rows = await screen.findByRole("list", { name: "Screen on this Mac" });
  const item = within(rows).getByText(name).closest("li");
  if (item === null) throw new Error(`no row ${name}`);
  return item;
}

/** The user comes back to the window, as from System Settings. */
function comeBack() {
  act(() => {
    window.dispatchEvent(new Event("focus"));
  });
}

beforeEach(() => {
  root.dataset["croffleDesktop"] = "true";
  root.dataset["croffleMac"] = "true";
  root.dataset["croffleScreenSetup"] = "true";
  mac.info.mockReset();
  mac.status.mockReset().mockResolvedValue(READY);
  mac.open.mockReset();
  mac.run.mockReset().mockResolvedValue(undefined);
});

afterEach(() => {
  root.removeAttribute("data-croffle-desktop");
  root.removeAttribute("data-croffle-mac");
  root.removeAttribute("data-croffle-screen-setup");
  root.removeAttribute("data-croffle-node");
});

it("waits for setup before checking a new node's screen permissions", async () => {
  const user = userEvent.setup();
  const panel = open(FRESH);
  const setup = await panel.findByRole("button", { name: "Set up node" });
  expect(mac.status).not.toHaveBeenCalled();
  await user.click(setup);
  expect(await row("Live view")).toHaveTextContent("Ready");
  await user.click(panel.getByRole("button", { name: "Cancel" }));
  const asked = mac.status.mock.calls.length;
  comeBack();
  expect(mac.status).toHaveBeenCalledTimes(asked);
  expect(mac.open).not.toHaveBeenCalled();
});

it("tells croffle's access from Cua Driver's, and holds nothing up", async () => {
  mac.status.mockResolvedValue({
    recording: true,
    accessibility: false,
    driver: "needs_permissions",
  });
  const user = userEvent.setup();
  const panel = await openSetup(user);

  expect(await row("Live view")).toHaveTextContent(
    "Ready · Screen Recording for croffle",
  );
  expect(await row("Take over")).toHaveTextContent(
    "Off · Accessibility for croffle",
  );
  expect(await row("Computer Use")).toHaveTextContent(
    "Off · Screen Recording and Accessibility for Cua Driver",
  );
  expect(
    panel.queryByRole("button", { name: "Allow: Live view" }),
  ).not.toBeInTheDocument();
  // Opening the panel asks macOS for nothing.
  expect(mac.open).not.toHaveBeenCalled();

  await user.click(panel.getByRole("button", { name: "Allow and start" }));
  expect(mac.run.mock.calls).toEqual([
    ["computer_start", { setup: { scopes: 31, bot_ids: null } }],
  ]);
});

it("leaves the Mac alone once Screen is cleared", async () => {
  const user = userEvent.setup();
  const panel = await openSetup(user);
  await row("Live view");
  await user.click(panel.getByRole("checkbox", { name: "Screen" }));
  expect(panel.queryByText("Screen on this Mac")).not.toBeInTheDocument();

  const asked = mac.status.mock.calls.length;
  comeBack();
  // Allowed, the node is set up without Screen, which then stays so.
  mac.run.mockImplementation(() => {
    mac.info.mockResolvedValue({
      ...RUNNING,
      scopes: 27,
      granted_scopes: 27,
      effective_scopes: 27,
    });
    act(() => {
      root.dataset["croffleNode"] = "ready";
      window.dispatchEvent(new Event("croffle-node"));
    });
    return Promise.resolve();
  });
  await user.click(panel.getByRole("button", { name: "Allow and start" }));
  expect(mac.run.mock.calls).toEqual([
    ["computer_start", { setup: { scopes: 27, bot_ids: null } }],
  ]);
  expect(
    await panel.findByRole("button", { name: "Change access" }),
  ).toBeVisible();
  comeBack();
  expect(mac.status).toHaveBeenCalledTimes(asked);
});

it("checks once more when the user comes back from System Settings", async () => {
  const off: ScreenStatus = { ...READY, recording: false };
  mac.status.mockResolvedValue(off);
  mac.open.mockResolvedValue(off);
  const user = userEvent.setup();
  const panel = await openSetup(user);
  await user.click(
    await panel.findByRole("button", { name: "Allow: Live view" }),
  );
  expect(mac.open.mock.calls).toEqual([["recording"]]);
  expect(await row("Live view")).toHaveTextContent("Quit and reopen croffle.");

  const asked = mac.status.mock.calls.length;
  mac.status.mockResolvedValue(READY);
  // One return reaches the page as several events.
  act(() => {
    document.dispatchEvent(new Event("visibilitychange"));
    window.dispatchEvent(new Event("croffle-show"));
    window.dispatchEvent(new Event("focus"));
  });
  await waitFor(() => {
    expect(panel.getByText("Live view").closest("li")).toHaveTextContent(
      "Ready · Screen Recording for croffle",
    );
  });
  expect(mac.status).toHaveBeenCalledTimes(asked + 1);
  expect(
    panel.queryByRole("button", { name: "Allow: Live view" }),
  ).not.toBeInTheDocument();
});

it.each([
  ["recording", "Live view", "Take over"],
  ["accessibility", "Take over", "Live view"],
] as const)(
  "only rechecks %s after Allow until macOS confirms it",
  async (action, name, other) => {
    const off = { ...READY, recording: false, accessibility: false };
    mac.status.mockResolvedValue(off);
    mac.open.mockResolvedValue(off);
    const user = userEvent.setup();
    const panel = await openSetup(user);
    const allow = { name: `Allow: ${name}` };
    const check = { name: `Check again: ${name}` };
    await user.click(await panel.findByRole("button", allow));
    const item = await row(name);
    expect(item).toHaveTextContent("Off");
    expect(item).toHaveTextContent("System Settings");
    expect(item).toHaveTextContent("Quit and reopen croffle.");
    expect(panel.queryByRole("button", allow)).not.toBeInTheDocument();
    expect(
      panel.getByRole("button", { name: `Allow: ${other}` }),
    ).toBeEnabled();

    const checks = mac.status.mock.calls.length;
    await user.click(panel.getByRole("button", check));
    expect(mac.status).toHaveBeenCalledTimes(checks + 1);
    expect(item).toHaveTextContent("Off");
    mac.status.mockResolvedValue({ ...off, [action]: true });
    await user.click(panel.getByRole("button", check));
    expect(item).toHaveTextContent("Ready");
    expect(item).not.toHaveTextContent("System Settings");
    expect(within(item).queryByRole("button")).not.toBeInTheDocument();

    mac.status.mockResolvedValue(off);
    comeBack();
    expect(await panel.findByRole("button", allow)).toBeEnabled();
    expect(item).not.toHaveTextContent("System Settings");
    expect(mac.open.mock.calls).toEqual([[action]]);
  },
);

it("can retry a cancelled Allow and a later revocation", async () => {
  mac.status.mockResolvedValue({ ...READY, recording: false });
  mac.open.mockRejectedValueOnce("cancelled").mockResolvedValue(READY);
  const user = userEvent.setup();
  const panel = await openSetup(user);
  const allow = { name: "Allow: Live view" };
  await user.click(await panel.findByRole("button", allow));
  expect(panel.queryByRole("alert")).not.toBeInTheDocument();
  await user.click(panel.getByRole("button", allow));
  expect(await row("Live view")).toHaveTextContent("Ready");
  comeBack();
  expect(await panel.findByRole("button", allow)).toBeEnabled();
  expect(mac.open.mock.calls).toEqual([["recording"], ["recording"]]);
});

it("shows a failure only where it belongs, and can try again", async () => {
  const off: ScreenStatus = {
    recording: false,
    accessibility: false,
    driver: "ready",
  };
  mac.status.mockResolvedValue(off);
  mac.open.mockRejectedValueOnce("unavailable");
  const user = userEvent.setup();
  const panel = await openSetup(user);
  const allow = await panel.findByRole("button", { name: "Allow: Take over" });
  await user.click(allow);

  const takeOver = await row("Take over");
  expect(await within(takeOver).findByRole("alert")).toHaveTextContent(
    "Go to System Settings → Privacy & Security → Accessibility.",
  );
  expect(panel.getAllByRole("alert")).toHaveLength(1);
  expect(panel.getByRole("button", { name: "Allow: Live view" })).toBeEnabled();

  mac.open.mockResolvedValue({ ...off, accessibility: true });
  await user.click(allow);
  await waitFor(() => {
    expect(takeOver).toHaveTextContent("Ready · Accessibility for croffle");
  });
  expect(panel.queryByRole("alert")).not.toBeInTheDocument();
});

it("takes the user's no in the app without an error", async () => {
  mac.status.mockResolvedValue({ ...READY, driver: "available" });
  mac.open.mockRejectedValue("cancelled");
  const user = userEvent.setup();
  const panel = await openSetup(user);
  const button = await panel.findByRole("button", {
    name: "Check access: Computer Use",
  });
  await user.click(button);
  expect(mac.open.mock.calls).toEqual([["driver"]]);
  await waitFor(() => {
    expect(button).toHaveAttribute("aria-busy", "false");
  });
  expect(panel.queryByRole("alert")).not.toBeInTheDocument();
});

it("distinguishes granted Cua permissions from verified capture", async () => {
  mac.status.mockResolvedValue({ ...READY, driver: "granted" });
  const panel = await openSetup();
  const driver = await row("Computer Use");
  expect(driver).toHaveTextContent(
    "Cua Driver permissions granted · Screen capture not verified",
  );
  expect(driver).not.toHaveTextContent("Ready");
  expect(within(driver).queryByRole("button")).not.toBeInTheDocument();
  expect(panel.queryByText("Can finish later")).not.toBeInTheDocument();

  mac.status.mockResolvedValue(READY);
  comeBack();
  await waitFor(() => {
    expect(driver).toHaveTextContent("Ready");
  });
  mac.status.mockResolvedValue({ ...READY, driver: "needs_permissions" });
  comeBack();
  expect(
    await panel.findByRole("button", { name: "Allow: Computer Use" }),
  ).toBeEnabled();
  expect(mac.open).not.toHaveBeenCalled();
});

it.each([
  ["missing", "Get Cua Driver", "ready"],
  ["invalid", "Get Cua Driver", "ready"],
  ["outdated", "Update Cua Driver", "ready"],
  ["outdated", "Update Cua Driver", "granted"],
] as const)(
  "replaces a %s driver via %s and advises restart when %s",
  async (driver, label, replacement) => {
    const before: ScreenStatus = { ...READY, driver };
    mac.status.mockResolvedValue(before);
    mac.open.mockResolvedValue(before);
    const user = userEvent.setup();
    const panel = open(RUNNING);
    await user.click(
      await panel.findByRole("button", { name: "Set up screen" }),
    );
    expect(
      panel.getByRole("region", { name: "Screen on this Mac" }),
    ).toHaveFocus();
    await user.click(
      panel.getByRole("button", { name: `${label}: Computer Use` }),
    );
    expect(mac.open.mock.calls).toEqual([["install"]]);
    expect(await row("Computer Use")).toHaveTextContent(
      "then restart the node.",
    );

    mac.status.mockResolvedValue({ ...READY, driver: replacement });
    comeBack();
    expect(
      await panel.findByText(
        "Restart the node so that bots can use Cua Driver.",
      ),
    ).toBeVisible();
    expect(panel.getByRole("button", { name: "Apply changes" })).toBeDisabled();
    expect(panel.getByRole("button", { name: "Stop node" })).toBeEnabled();
    expect(mac.run).not.toHaveBeenCalled();
  },
);

it("does not speak of a restart before the node ever ran", async () => {
  mac.status.mockResolvedValue({ ...READY, driver: "outdated" });
  const panel = await openSetup();
  expect(await row("Computer Use")).toHaveTextContent(
    "Update it to 0.78.0 or later, then come back.",
  );
  mac.status.mockResolvedValue(READY);
  comeBack();
  await waitFor(() => {
    expect(panel.getByText("Computer Use").closest("li")).toHaveTextContent(
      "Ready",
    );
  });
  expect(panel.queryByText(/restart the node/iu)).not.toBeInTheDocument();
});

it("needs only croffle's own access for the driver inside it", async () => {
  mac.status.mockResolvedValue({
    recording: false,
    accessibility: false,
    driver: "included",
  });
  const panel = await openSetup();
  const driver = await row("Computer Use");
  for (const [recording, accessibility] of [
    [true, false],
    [false, true],
  ] as const) {
    expect(driver).toHaveTextContent("Off · Needs both permissions above");
    expect(within(driver).queryByRole("button")).not.toBeInTheDocument();
    mac.status.mockResolvedValue({
      recording,
      accessibility,
      driver: "included",
    });
    comeBack();
    await waitFor(() => {
      expect(panel.getAllByRole("button", { name: /^Allow: / })).toHaveLength(
        1,
      );
    });
  }
  expect(driver).toHaveTextContent("Off · Needs both permissions above");

  mac.status.mockResolvedValue({ ...READY, driver: "included" });
  comeBack();
  await waitFor(() => {
    expect(driver).toHaveTextContent(
      "Ready · Screen Recording and Accessibility for croffle",
    );
  });
  expect(within(driver).queryByRole("button")).not.toBeInTheDocument();
  expect(panel.queryByText(/Cua ?Driver/u)).not.toBeInTheDocument();
});

it("has a damaged croffle reinstalled, not Cua Driver", async () => {
  mac.status.mockResolvedValue({ ...READY, driver: "damaged" });
  const panel = await openSetup();
  const driver = await row("Computer Use");
  expect(driver).toHaveTextContent("Off");
  expect(driver).toHaveTextContent("Reinstall croffle.");
  expect(within(driver).queryByRole("button")).not.toBeInTheDocument();
  expect(panel.queryByText(/Cua ?Driver/u)).not.toBeInTheDocument();
});

it.each([
  [
    { recording: false, accessibility: false, driver: "included" },
    "Live view, Take over, and Computer Use",
  ],
  [
    { recording: true, accessibility: false, driver: "included" },
    "Take over and Computer Use",
  ],
  [{ ...READY, driver: "damaged" }, "Computer Use"],
] as const)("sums up %o for a running node", async (status, names) => {
  mac.status.mockResolvedValue(status);
  const panel = open(RUNNING);
  expect(
    await panel.findByText(`Check the screen setup: ${names}.`),
  ).toBeVisible();

  mac.status.mockResolvedValue({ ...READY, driver: "included" });
  comeBack();
  await waitFor(() => {
    expect(
      panel.queryByRole("button", { name: "Set up screen" }),
    ).not.toBeInTheDocument();
  });
});

it("does not guess about a driver it cannot tell about", async () => {
  mac.status.mockResolvedValue({ ...READY, driver: "unknown" });
  const user = userEvent.setup();
  const panel = await openSetup(user);
  expect(await row("Computer Use")).toHaveTextContent(
    "Cua Driver could not be checked",
  );
  mac.status.mockResolvedValue(READY);
  await user.click(
    panel.getByRole("button", { name: "Check again: Computer Use" }),
  );
  await waitFor(() => {
    expect(panel.getByText("Computer Use").closest("li")).toHaveTextContent(
      "Ready",
    );
  });
  expect(mac.open).not.toHaveBeenCalled();
});

it("falls back to the steps by hand while the check fails", async () => {
  mac.status.mockRejectedValue("unavailable");
  const user = userEvent.setup();
  const panel = await openSetup(user);
  expect(await panel.findByRole("alert")).toHaveTextContent(
    "Could not check what macOS allows.",
  );
  expect(panel.getByText("Quit and reopen croffle.")).toBeVisible();
  expect(panel.getByRole("button", { name: "Allow and start" })).toBeEnabled();

  mac.status.mockResolvedValue(READY);
  await user.click(panel.getByRole("button", { name: "Try again" }));
  expect(await row("Live view")).toHaveTextContent("Ready");
  expect(panel.queryByRole("alert")).not.toBeInTheDocument();
});

it.each(["ready", "granted", "available", "custom"] as const)(
  "keeps a running node clean while its driver is %s",
  async (driver) => {
    mac.status.mockResolvedValue({ ...READY, recording: false, driver });
    const panel = open(RUNNING);
    expect(
      await panel.findByText("Check the screen setup: Live view."),
    ).toBeVisible();

    mac.status.mockResolvedValue({ ...READY, driver });
    comeBack();
    await waitFor(() => {
      expect(
        panel.queryByRole("button", { name: "Set up screen" }),
      ).not.toBeInTheDocument();
    });
    expect(panel.getByRole("button", { name: "Change access" })).toBeVisible();
  },
);

it("does not check for a node whose screen the server withholds", async () => {
  const panel = open({ ...RUNNING, granted_scopes: 27, effective_scopes: 27 });
  const withheld = await panel.findByText("Off on the server");
  expect(withheld.parentElement).toHaveTextContent("Screen");
  comeBack();
  expect(mac.status).not.toHaveBeenCalled();
});

it("gives an older Mac app the steps, and asks it nothing it cannot answer", async () => {
  root.removeAttribute("data-croffle-screen-setup");
  const panel = await openSetup();
  expect(await panel.findByText("Screen on this Mac")).toBeVisible();
  expect(panel.getByText(/turn on both croffle and CuaDriver/u)).toBeVisible();
  comeBack();
  expect(vi.mocked(invoke).mock.calls.map(([command]) => command)).toEqual([
    "computer_info",
  ]);
});

it("shows nothing about macOS in the Windows app", async () => {
  root.removeAttribute("data-croffle-mac");
  root.removeAttribute("data-croffle-screen-setup");
  const panel = await openSetup();
  expect(await panel.findByRole("checkbox", { name: "Screen" })).toBeChecked();
  expect(panel.queryByText("Screen on this Mac")).not.toBeInTheDocument();
});
