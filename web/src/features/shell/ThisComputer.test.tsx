import { invoke } from "@tauri-apps/api/core";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { showNode } from "../../desktop";
import type { Computer } from "./computer";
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
  bots: [
    { id: 1, name: "Helper" },
    { id: 2, name: "Writer" },
  ],
  bot_ids: null,
  scopes: 31,
  granted_scopes: 0,
  effective_scopes: null,
  node_id: null,
  problem: null,
};
/** Set up here with Shell and Files, of which the server allows Files. */
const STOPPED: Computer = {
  ...FRESH,
  state: "stopped",
  bot_ids: [2],
  scopes: 3,
  granted_scopes: 2,
  node_id: 8,
};

/** The app: what it tells about the node, and what it does when asked. */
const app = {
  info: vi.fn<() => Promise<Computer>>(),
  run: vi.fn<(command: string, args: unknown) => Promise<void>>(),
};

/** What the app does when the node changes its state. */
function report(state: string) {
  act(() => {
    root.dataset["croffleNode"] = state;
    window.dispatchEvent(new Event("croffle-node"));
  });
}

/** Opens the dialog for a node the app describes as `info`. */
function open(info: Computer) {
  app.info.mockResolvedValue(info);
  root.dataset["croffleNode"] = info.state;
  render(<ThisComputer />);
  act(showNode);
  return within(screen.getByRole("dialog", { name: "Node on this computer" }));
}

beforeEach(() => {
  root.dataset["croffleDesktop"] = "true";
  app.info.mockReset();
  app.run.mockReset().mockResolvedValue(undefined);
  vi.mocked(invoke)
    .mockReset()
    .mockImplementation((command, args) =>
      command === "computer_info" ? app.info() : app.run(command, args),
    );
});

afterEach(() => {
  root.removeAttribute("data-croffle-desktop");
  root.removeAttribute("data-croffle-node");
});

it("sets up a new node with exactly what is left checked", async () => {
  const user = userEvent.setup();
  const dialog = open(FRESH);
  expect(await dialog.findByRole("checkbox", { name: "Shell" })).toBeChecked();
  expect(dialog.getByRole("checkbox", { name: "All" })).toBeChecked();

  for (const name of ["Shell", "Screen", "MCP", "Browser", "Helper"]) {
    await user.click(dialog.getByRole("checkbox", { name }));
  }
  expect(dialog.getByRole("checkbox", { name: "All" })).not.toBeChecked();

  app.run.mockImplementation(() => {
    app.info.mockResolvedValue({ ...STOPPED, state: "connecting", scopes: 2 });
    report("connecting");
    return Promise.resolve();
  });
  await user.click(dialog.getByRole("button", { name: "Allow and start" }));
  expect(app.run.mock.calls).toEqual([
    ["computer_start", { setup: { scopes: 2, bot_ids: [2] } }],
  ]);
  expect(
    await dialog.findByRole("button", { name: "Stop node" }),
  ).toBeVisible();
  expect(dialog.queryByRole("checkbox")).not.toBeInTheDocument();
});

it("tells who can do what with the choices", async () => {
  const user = userEvent.setup();
  const dialog = open(FRESH);
  expect(
    await dialog.findByText(
      "All bots and your paired devices can act as you on this computer.",
    ),
  ).toBeVisible();
  for (const name of ["Shell", "Screen", "MCP", "Browser", "Helper"]) {
    await user.click(dialog.getByRole("checkbox", { name }));
  }
  expect(
    dialog.getByText(
      "The selected bot and your paired devices can read and change files in your home folder.",
    ),
  ).toBeVisible();
});

it("needs a permission and a bot", async () => {
  const user = userEvent.setup();
  const dialog = open(FRESH);
  await user.click(await dialog.findByRole("checkbox", { name: "All" }));
  expect(dialog.getByText("Select at least one bot.")).toBeVisible();
  expect(
    dialog.getByRole("button", { name: "Allow and start" }),
  ).toBeDisabled();
});

it("starts a node that is set up without changing its access", async () => {
  const user = userEvent.setup();
  const dialog = open(STOPPED);
  await user.click(await dialog.findByRole("button", { name: "Start node" }));
  expect(app.run.mock.calls).toEqual([["computer_start", { setup: null }]]);
});

it("distinguishes live access from a wider local or server grant", async () => {
  const dialog = open({
    ...STOPPED,
    state: "ready",
    scopes: 7,
    granted_scopes: 14,
    effective_scopes: 10,
  });
  const available = await dialog.findByText("Available now");
  expect(available.parentElement).toHaveTextContent("Files");
  expect(available.parentElement).not.toHaveTextContent(
    /Shell|Screen|Browser/u,
  );
  expect(dialog.getByText("Unavailable now").parentElement).toHaveTextContent(
    "Screen",
  );
  expect(dialog.getByText("Off on the server").parentElement).toHaveTextContent(
    "Shell",
  );
  expect(
    dialog.getByText("Off on this computer").parentElement,
  ).toHaveTextContent("Browser");
  expect(dialog.getByRole("list", { name: "Allowed bots" })).toHaveTextContent(
    "Writer",
  );
});

it("has a node with another folder allowed anew, with no more than before", async () => {
  const user = userEvent.setup();
  const dialog = open({ ...STOPPED, needs_review: true });
  expect(
    await dialog.findByText(/now works in your home folder/u),
  ).toBeVisible();
  expect(
    dialog.queryByRole("button", { name: "Start node" }),
  ).not.toBeInTheDocument();
  // Withdrawn on the server, so not suggested again.
  expect(dialog.getByRole("checkbox", { name: "Shell" })).not.toBeChecked();
  await user.click(dialog.getByRole("button", { name: "Allow and start" }));
  expect(app.run.mock.calls).toEqual([
    ["computer_start", { setup: { scopes: 2, bot_ids: [2] } }],
  ]);
});

it("keeps the choices without an error when the user declines in the app", async () => {
  const user = userEvent.setup();
  const dialog = open(FRESH);
  await user.click(await dialog.findByRole("checkbox", { name: "Shell" }));
  app.run.mockRejectedValue("cancelled");
  await user.click(dialog.getByRole("button", { name: "Allow and start" }));
  await waitFor(() => {
    expect(
      dialog.getByRole("button", { name: "Allow and start" }),
    ).toHaveAttribute("aria-busy", "false");
  });
  expect(dialog.getByRole("checkbox", { name: "Shell" })).not.toBeChecked();
  expect(dialog.queryByRole("alert")).not.toBeInTheDocument();
});

it("keeps the choices of a setup that stopped halfway, and can cancel it", async () => {
  const user = userEvent.setup();
  const dialog = open(FRESH);
  await user.click(await dialog.findByRole("checkbox", { name: "Shell" }));
  app.run.mockRejectedValueOnce("unavailable");
  app.info.mockResolvedValue({ ...FRESH, state: "orphan", node_id: 9 });
  await user.click(dialog.getByRole("button", { name: "Allow and start" }));
  report("orphan");
  expect(await dialog.findByRole("alert")).toHaveTextContent(
    "No answer from the server.",
  );
  expect(dialog.getByRole("checkbox", { name: "Shell" })).not.toBeChecked();

  await user.click(await dialog.findByRole("button", { name: "Cancel setup" }));
  expect(app.run.mock.lastCall).toEqual(["computer_cancel", undefined]);
});

it("shows the access of now when the app refuses an outdated one", async () => {
  const user = userEvent.setup();
  const dialog = open(STOPPED);
  await user.click(
    await dialog.findByRole("button", { name: "Change access" }),
  );
  await user.click(dialog.getByRole("checkbox", { name: "Shell" }));
  app.run.mockRejectedValue("forbidden");
  await user.click(dialog.getByRole("button", { name: "Allow and start" }));
  expect(await dialog.findByRole("alert")).toHaveTextContent(
    "Check what is shown now, then try again.",
  );
  expect(dialog.getByRole("button", { name: "Start node" })).toBeEnabled();
  expect(dialog.getByText("Off on the server").parentElement).toHaveTextContent(
    "Shell",
  );
});

it("starts nothing without the home folder, until it is back", async () => {
  const user = userEvent.setup();
  const dialog = open({ ...FRESH, home_available: false });
  expect(await dialog.findByRole("alert")).toHaveTextContent(
    "Your home folder cannot be used right now.",
  );
  expect(
    dialog.getByRole("button", { name: "Allow and start" }),
  ).toBeDisabled();
  expect(dialog.getByRole("button", { name: "Cancel" })).toBeEnabled();

  app.info.mockResolvedValue(FRESH);
  await user.click(dialog.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(
      dialog.getByRole("button", { name: "Allow and start" }),
    ).toBeEnabled();
  });
  expect(dialog.queryByRole("alert")).not.toBeInTheDocument();
});

it("offers one recovery if the home folder disappears during start", async () => {
  const user = userEvent.setup();
  const dialog = open(STOPPED);
  const start = await dialog.findByRole("button", { name: "Start node" });
  app.info.mockResolvedValue({ ...STOPPED, home_available: false });
  app.run.mockRejectedValue("folder");
  await user.click(start);
  expect(await dialog.findByRole("alert")).toHaveTextContent(
    "Your home folder cannot be used right now.",
  );
  expect(start).toBeDisabled();
  app.info.mockResolvedValue(STOPPED);
  await user.click(dialog.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(start).toBeEnabled();
  });
  expect(dialog.queryByRole("alert")).not.toBeInTheDocument();
});

it.each([
  ["store", "Node stopped, but it may start again when you reopen croffle."],
  ["unavailable", "The node did not stop. Quit croffle to stop it."],
])("tells what a Stop that failed with %s left", async (code, problem) => {
  const user = userEvent.setup();
  const dialog = open({ ...STOPPED, state: "ready" });
  app.run.mockRejectedValue(code);
  await user.click(await dialog.findByRole("button", { name: "Stop node" }));
  expect(await dialog.findByRole("alert")).toHaveTextContent(problem);
});

it("still warns once the node shows as stopped", async () => {
  const user = userEvent.setup();
  const dialog = open({ ...STOPPED, state: "ready" });
  await dialog.findByRole("button", { name: "Change access" });
  const refuse = vi.fn<() => Promise<void>>().mockRejectedValue("store");
  app.run.mockImplementation(() => {
    app.info.mockResolvedValue(STOPPED);
    report("stopped");
    return refuse();
  });
  const asked = app.info.mock.calls.length;
  await user.click(dialog.getByRole("button", { name: "Stop node" }));

  expect(
    await dialog.findByRole("button", { name: "Start node" }),
  ).toBeEnabled();
  // Also after the app was asked again.
  await waitFor(() => {
    expect(app.info.mock.calls.length).toBeGreaterThan(asked);
  });
  expect(dialog.getByRole("status")).toHaveTextContent("Stopped");
  expect(dialog.getByRole("alert")).toHaveTextContent(
    "Node stopped, but it may start again when you reopen croffle.",
  );
});

it("leaves Stop in place when the first answer comes in", async () => {
  let tell: (computer: Computer) => void = () => undefined;
  app.info.mockImplementation(
    () =>
      new Promise((resolve) => {
        tell = resolve;
      }),
  );
  root.dataset["croffleNode"] = "ready";
  render(<ThisComputer />);
  act(showNode);
  const stop = screen.getByRole("button", { name: "Stop node" });

  tell({ ...STOPPED, state: "ready" });
  expect(
    await screen.findByRole("button", { name: "Change access" }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "Stop node" })).toBe(stop);
});

it("can stop a running node while the server does not answer", async () => {
  const user = userEvent.setup();
  app.info.mockRejectedValue("unavailable");
  root.dataset["croffleNode"] = "connecting";
  render(<ThisComputer />);
  act(showNode);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "No answer from the server.",
  );
  expect(screen.getByRole("button", { name: "Try again" })).toBeEnabled();
  await user.click(screen.getByRole("button", { name: "Stop node" }));
  expect(app.run.mock.calls).toEqual([["computer_stop", undefined]]);
  report("stopped");
  await waitFor(() => {
    expect(
      screen.queryByRole("button", { name: "Stop node" }),
    ).not.toBeInTheDocument();
  });
});
