import { invoke } from "@tauri-apps/api/core";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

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
  can_apply: true,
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

/** Opens the panel for a node the app describes as `info`. */
function open(info: Computer) {
  app.info.mockResolvedValue(info);
  root.dataset["croffleNode"] = info.state;
  render(<ThisComputer />);
  return within(screen.getByRole("region", { name: "This computer" }));
}

async function openSetup(user: UserEvent, info = FRESH) {
  const panel = open(info);
  await user.click(await panel.findByRole("button", { name: "Set up node" }));
  return panel;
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

it("cancels setup inline and discards unsubmitted changes", async () => {
  const user = userEvent.setup();
  const panel = open(FRESH);
  const setup = await panel.findByRole("button", { name: "Set up node" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(panel.queryByRole("checkbox")).not.toBeInTheDocument();

  await user.click(setup);
  await user.click(panel.getByRole("checkbox", { name: "Shell" }));
  await user.click(panel.getByRole("button", { name: "Cancel" }));
  expect(panel.queryByRole("checkbox")).not.toBeInTheDocument();
  const again = panel.getByRole("button", { name: "Set up node" });
  expect(again).toHaveFocus();
  await user.click(again);
  expect(panel.getByRole("checkbox", { name: "Shell" })).toBeChecked();
  expect(app.run).not.toHaveBeenCalled();
});

it("sets up a new node with exactly what is left checked", async () => {
  const user = userEvent.setup();
  const panel = await openSetup(user);
  expect(await panel.findByRole("checkbox", { name: "Shell" })).toBeChecked();
  expect(panel.getByRole("checkbox", { name: "All" })).toBeChecked();

  for (const name of ["Shell", "Screen", "MCP", "Browser", "Helper"]) {
    await user.click(panel.getByRole("checkbox", { name }));
  }
  expect(panel.getByRole("checkbox", { name: "All" })).not.toBeChecked();

  app.run.mockImplementation(() => {
    app.info.mockResolvedValue({ ...STOPPED, state: "connecting", scopes: 2 });
    report("connecting");
    return Promise.resolve();
  });
  await user.click(panel.getByRole("button", { name: "Allow and start" }));
  expect(app.run.mock.calls).toEqual([
    ["computer_start", { setup: { scopes: 2, bot_ids: [2] } }],
  ]);
  expect(await panel.findByRole("button", { name: "Stop node" })).toBeVisible();
  expect(panel.queryByRole("checkbox")).not.toBeInTheDocument();
});

it("tells who can do what with the choices", async () => {
  const user = userEvent.setup();
  const panel = await openSetup(user);
  expect(
    await panel.findByText(
      "All bots and your paired devices can act as you on this computer.",
    ),
  ).toBeVisible();
  for (const name of ["Shell", "Screen", "MCP", "Browser", "Helper"]) {
    await user.click(panel.getByRole("checkbox", { name }));
  }
  expect(
    panel.getByText(
      "The selected bot and your paired devices can read and change files in your home folder.",
    ),
  ).toBeVisible();
});

it("needs a permission and a bot", async () => {
  const user = userEvent.setup();
  const panel = await openSetup(user);
  await user.click(await panel.findByRole("checkbox", { name: "All" }));
  expect(panel.getByText("Select at least one bot.")).toBeVisible();
  expect(panel.getByRole("button", { name: "Allow and start" })).toBeDisabled();
});

it("starts a node that is set up without changing its access", async () => {
  const user = userEvent.setup();
  const panel = open(STOPPED);
  await user.click(await panel.findByRole("button", { name: "Start node" }));
  expect(app.run.mock.calls).toEqual([["computer_start", { setup: null }]]);
});

it.each(["waiting", "denied"])(
  "offers review instead of a second access action while %s",
  async (state) => {
    const user = userEvent.setup();
    const panel = open({
      ...STOPPED,
      state,
      granted_scopes: state === "waiting" ? 0 : 8,
      effective_scopes: 0,
    });
    const review = await panel.findByRole("button", { name: /access/iu });
    expect(review).toHaveAccessibleName("Review access");
    await user.click(review);
    expect(panel.getByRole("button", { name: "Apply changes" })).toBeDisabled();
    expect(panel.getByRole("button", { name: "Stop node" })).toBeEnabled();
    await user.click(panel.getByRole("button", { name: "Cancel" }));
    expect(panel.getByRole("button", { name: "Review access" })).toHaveFocus();
    expect(app.run).not.toHaveBeenCalled();
  },
);

it("ignores reselecting the same bots in another order but distinguishes All", async () => {
  const user = userEvent.setup();
  const panel = open({ ...STOPPED, state: "ready", bot_ids: [2, 1] });
  await user.click(await panel.findByRole("button", { name: "Change access" }));
  const apply = panel.getByRole("button", { name: "Apply changes" });
  expect(apply).toBeDisabled();
  const helper = panel.getByRole("checkbox", { name: "Helper" });
  await user.click(helper);
  expect(apply).toBeEnabled();
  await user.click(helper);
  expect(apply).toBeDisabled();
  await user.click(panel.getByRole("checkbox", { name: "All" }));
  expect(apply).toBeEnabled();
  expect(panel.queryByText(/restart|reconnect/iu)).not.toBeInTheDocument();
  await user.click(apply);
  expect(app.run.mock.calls).toEqual([
    ["computer_apply", { setup: { scopes: 2, bot_ids: null } }],
  ]);
});

it("applies only the bots during work even when both sides withhold permissions", async () => {
  const user = userEvent.setup();
  const busy = {
    ...STOPPED,
    state: "busy",
    scopes: 3,
    granted_scopes: 10,
    effective_scopes: 2,
  };
  const panel = open(busy);
  await user.click(await panel.findByRole("button", { name: "Change access" }));
  const shell = panel.getByRole("checkbox", { name: "Shell" });
  expect(shell).not.toBeChecked();
  expect(panel.getByRole("checkbox", { name: "Browser" })).not.toBeChecked();
  await user.click(shell);
  await user.click(shell);
  const apply = panel.getByRole("button", { name: "Apply changes" });
  expect(apply).toBeDisabled();
  await user.click(panel.getByRole("checkbox", { name: "Helper" }));
  expect(panel.queryByText(/restart|reconnect/iu)).not.toBeInTheDocument();

  let finish: (() => void) | undefined;
  app.run.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  await user.click(apply);
  expect(panel.getByRole("button", { name: "Applying…" })).toHaveAttribute(
    "aria-busy",
    "true",
  );
  expect(panel.getByRole("button", { name: "Stop node" })).toBeEnabled();
  expect(shell).toBeDisabled();
  app.info.mockResolvedValue({ ...busy, bot_ids: [1, 2] });
  finish?.();
  const allowed = await panel.findByRole("list", { name: "Allowed bots" });
  expect(
    within(allowed)
      .getAllByRole("listitem")
      .map((item) => item.textContent),
  ).toEqual(["Helper", "Writer"]);
  expect(panel.getByRole("status")).toHaveTextContent("Running, in use");
  expect(
    panel.getByRole("group", { name: "Off on the server" }),
  ).toHaveTextContent("Shell");
  expect(
    panel.getByRole("group", { name: "Off on this computer" }),
  ).toHaveTextContent("Browser");
  expect(app.run.mock.calls).toEqual([
    ["computer_apply", { setup: { scopes: 2, bot_ids: [1, 2] } }],
  ]);
});

it("saves permissions on a stopped node without starting it", async () => {
  const user = userEvent.setup();
  const panel = open(STOPPED);
  await user.click(await panel.findByRole("button", { name: "Change access" }));
  await user.click(panel.getByRole("checkbox", { name: "Browser" }));
  expect(panel.queryByText(/restart|reconnect/iu)).not.toBeInTheDocument();
  app.info.mockResolvedValue({ ...STOPPED, scopes: 10, granted_scopes: 10 });
  await user.click(panel.getByRole("button", { name: "Apply changes" }));
  expect(app.run.mock.calls).toEqual([
    ["computer_apply", { setup: { scopes: 10, bot_ids: [2] } }],
  ]);
  const saved = within(
    await panel.findByRole("group", { name: "Saved access" }),
  );
  expect(saved.getByText("Files")).toBeVisible();
  expect(saved.getByText("Browser")).toBeVisible();
  expect(saved.queryByText("Shell")).not.toBeInTheDocument();
  expect(panel.getByRole("button", { name: "Start node" })).toBeEnabled();
});

it("warns only for the interruption the running node would actually need", async () => {
  const user = userEvent.setup();
  const panel = open({ ...STOPPED, state: "ready" });
  await user.click(await panel.findByRole("button", { name: "Change access" }));
  const apply = panel.getByRole("button", { name: "Apply changes" });
  expect(panel.queryByText(/restart|reconnect/iu)).not.toBeInTheDocument();
  await user.click(panel.getByRole("checkbox", { name: "Shell" }));
  expect(panel.getByText(/may reconnect/iu)).toBeVisible();
  expect(panel.queryByText(/restart/iu)).not.toBeInTheDocument();
  await user.click(panel.getByRole("checkbox", { name: "Browser" }));
  expect(panel.getByText(/restarts the node and ends/iu)).toBeVisible();
  expect(panel.queryByText(/reconnect/iu)).not.toBeInTheDocument();
  const writer = panel.getByRole("checkbox", { name: "Writer" });
  await user.click(writer);
  expect(apply).toBeDisabled();
  expect(panel.queryByText(/restart|reconnect/iu)).not.toBeInTheDocument();
  await user.click(writer);
  app.run.mockRejectedValueOnce("cancelled");
  await user.click(apply);
  expect(app.run.mock.calls).toEqual([
    ["computer_apply", { setup: { scopes: 11, bot_ids: [2] } }],
  ]);
  expect(panel.getByRole("checkbox", { name: "Browser" })).toBeChecked();
  expect(apply).toBeEnabled();
  expect(panel.queryByRole("alert")).not.toBeInTheDocument();
  await user.click(panel.getByRole("checkbox", { name: "Browser" }));
  await user.click(apply);
  expect(app.run.mock.lastCall).toEqual([
    "computer_apply",
    { setup: { scopes: 3, bot_ids: [2] } },
  ]);
});

it.each([
  ["ready", "Allow and restart"],
  ["stopped", "Allow and start"],
])("names the start on an older desktop when %s", async (state, label) => {
  const user = userEvent.setup();
  const legacy = { ...STOPPED, state };
  delete legacy.can_apply;
  const panel = open(legacy);
  await user.click(await panel.findByRole("button", { name: "Change access" }));
  await user.click(panel.getByRole("checkbox", { name: "Helper" }));
  await user.click(panel.getByRole("button", { name: label }));
  expect(app.run.mock.calls).toEqual([
    ["computer_start", { setup: { scopes: 2, bot_ids: [1, 2] } }],
  ]);
});

it("distinguishes live access from a wider local or server grant", async () => {
  const panel = open({
    ...STOPPED,
    state: "ready",
    scopes: 7,
    granted_scopes: 14,
    effective_scopes: 10,
  });
  const available = await panel.findByRole("group", { name: "Current access" });
  expect(within(available).getByText("Files")).toBeVisible();
  expect(available).not.toHaveTextContent(/Shell|Screen|Browser/u);
  expect(
    panel.getByRole("group", { name: "Unavailable now" }),
  ).toHaveTextContent("Screen");
  expect(
    panel.getByRole("group", { name: "Off on the server" }),
  ).toHaveTextContent("Shell");
  expect(
    panel.getByRole("group", { name: "Off on this computer" }),
  ).toHaveTextContent("Browser");
  expect(panel.getByRole("list", { name: "Allowed bots" })).toHaveTextContent(
    "Writer",
  );
});

it("distinguishes equal names and an unknown bot without showing IDs", async () => {
  const user = userEvent.setup();
  const panel = open({
    ...STOPPED,
    node_id: 79001,
    bots: [
      { id: 81001, name: "Helper" },
      { id: 81002, name: "Helper" },
    ],
    bot_ids: [81002, 81003],
  });
  const allowed = await panel.findByRole("list", { name: "Allowed bots" });
  expect(allowed).toHaveTextContent("Helper (2)");
  expect(allowed).toHaveTextContent("Unknown bot");

  function expectNoIds() {
    const ids = /79001|8100[123]/u;
    const region = screen.getByRole("region", { name: "This computer" });
    expect(region).not.toHaveTextContent(ids);
    expect(region).not.toHaveAccessibleDescription(ids);
    expect(panel.queryByTitle(ids)).not.toBeInTheDocument();
    expect(panel.queryByLabelText(ids)).not.toBeInTheDocument();
  }

  expectNoIds();
  await user.click(panel.getByRole("button", { name: "Change access" }));
  const first = panel.getByRole("checkbox", { name: "Helper (1)" });
  expect(first).not.toBeChecked();
  expect(panel.getByRole("checkbox", { name: "Helper (2)" })).toBeChecked();
  expectNoIds();
});

it("has a node with another folder allowed anew, with no more than before", async () => {
  const user = userEvent.setup();
  const panel = open({ ...STOPPED, needs_review: true });
  expect(
    await panel.findByText(/now works in your home folder/u),
  ).toBeVisible();
  expect(
    panel.queryByRole("button", { name: "Start node" }),
  ).not.toBeInTheDocument();
  // Withdrawn on the server, so not suggested again.
  expect(panel.getByRole("checkbox", { name: "Shell" })).not.toBeChecked();
  await user.click(panel.getByRole("button", { name: "Allow and start" }));
  expect(app.run.mock.calls).toEqual([
    ["computer_start", { setup: { scopes: 2, bot_ids: [2] } }],
  ]);
});

it("requires an explicit restart for a running node with a new home folder", async () => {
  const user = userEvent.setup();
  const panel = open({ ...STOPPED, needs_review: true, state: "ready" });
  await user.click(await panel.findByRole("button", { name: "Change access" }));
  expect(panel.getByText(/Restarting the node ends/u)).toBeVisible();
  await user.click(panel.getByRole("button", { name: "Allow and restart" }));
  expect(app.run.mock.calls).toEqual([
    ["computer_start", { setup: { scopes: 2, bot_ids: [2] } }],
  ]);
});

it("keeps the choices without an error when the user declines in the app", async () => {
  const user = userEvent.setup();
  const panel = await openSetup(user);
  await user.click(await panel.findByRole("checkbox", { name: "Shell" }));
  app.run.mockRejectedValue("cancelled");
  await user.click(panel.getByRole("button", { name: "Allow and start" }));
  await waitFor(() => {
    expect(
      panel.getByRole("button", { name: "Allow and start" }),
    ).toHaveAttribute("aria-busy", "false");
  });
  expect(panel.getByRole("checkbox", { name: "Shell" })).not.toBeChecked();
  expect(panel.queryByRole("alert")).not.toBeInTheDocument();
});

it("keeps the choices of a setup that stopped halfway, and can cancel it", async () => {
  const user = userEvent.setup();
  const panel = await openSetup(user);
  await user.click(await panel.findByRole("checkbox", { name: "Shell" }));
  app.run.mockRejectedValueOnce("unavailable");
  app.info.mockResolvedValue({ ...FRESH, state: "orphan", node_id: 9 });
  await user.click(panel.getByRole("button", { name: "Allow and start" }));
  report("orphan");
  expect(await panel.findByRole("alert")).toHaveTextContent(
    "No answer from the server.",
  );
  expect(panel.getByRole("checkbox", { name: "Shell" })).not.toBeChecked();

  await user.click(await panel.findByRole("button", { name: "Cancel setup" }));
  expect(app.run.mock.lastCall).toEqual(["computer_cancel", undefined]);
});

it("shows the access of now when the app refuses an outdated one", async () => {
  const user = userEvent.setup();
  const panel = open(STOPPED);
  await user.click(await panel.findByRole("button", { name: "Change access" }));
  await user.click(panel.getByRole("checkbox", { name: "Shell" }));
  app.run.mockRejectedValue("forbidden");
  await user.click(panel.getByRole("button", { name: "Apply changes" }));
  expect(app.run.mock.calls).toEqual([
    ["computer_apply", { setup: { scopes: 3, bot_ids: [2] } }],
  ]);
  expect(await panel.findByRole("alert")).toHaveTextContent(
    "Check what is shown now, then try again.",
  );
  expect(panel.getByRole("button", { name: "Start node" })).toBeEnabled();
  expect(
    panel.getByRole("group", { name: "Off on the server" }),
  ).toHaveTextContent("Shell");
});

it("starts nothing without the home folder, until it is back", async () => {
  const user = userEvent.setup();
  const panel = await openSetup(user, { ...FRESH, home_available: false });
  expect(await panel.findByRole("alert")).toHaveTextContent(
    "Your home folder cannot be used right now.",
  );
  expect(panel.getByRole("button", { name: "Allow and start" })).toBeDisabled();
  expect(panel.getByRole("button", { name: "Cancel" })).toBeEnabled();

  app.info.mockResolvedValue(FRESH);
  await user.click(panel.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(
      panel.getByRole("button", { name: "Allow and start" }),
    ).toBeEnabled();
  });
  expect(panel.queryByRole("alert")).not.toBeInTheDocument();
});

it("offers one recovery if the home folder disappears during start", async () => {
  const user = userEvent.setup();
  const panel = open(STOPPED);
  const start = await panel.findByRole("button", { name: "Start node" });
  app.info.mockResolvedValue({ ...STOPPED, home_available: false });
  app.run.mockRejectedValue("folder");
  await user.click(start);
  expect(await panel.findByRole("alert")).toHaveTextContent(
    "Your home folder cannot be used right now.",
  );
  expect(start).toBeDisabled();
  app.info.mockResolvedValue(STOPPED);
  await user.click(panel.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(start).toBeEnabled();
  });
  expect(panel.queryByRole("alert")).not.toBeInTheDocument();
});

it.each([
  ["store", "Node stopped, but it may start again when you reopen Croffle."],
  ["unavailable", "The node did not stop. Quit Croffle to stop it."],
])("tells what a Stop that failed with %s left", async (code, problem) => {
  const user = userEvent.setup();
  const panel = open({ ...STOPPED, state: "ready" });
  app.run.mockRejectedValue(code);
  await user.click(await panel.findByRole("button", { name: "Stop node" }));
  expect(await panel.findByRole("alert")).toHaveTextContent(problem);
});

it("still warns once the node shows as stopped", async () => {
  const user = userEvent.setup();
  const panel = open({ ...STOPPED, state: "ready" });
  await panel.findByRole("button", { name: "Change access" });
  const refuse = vi.fn<() => Promise<void>>().mockRejectedValue("store");
  app.run.mockImplementation(() => {
    app.info.mockResolvedValue(STOPPED);
    report("stopped");
    return refuse();
  });
  const asked = app.info.mock.calls.length;
  await user.click(panel.getByRole("button", { name: "Stop node" }));

  expect(
    await panel.findByRole("button", { name: "Start node" }),
  ).toBeEnabled();
  // Also after the app was asked again.
  await waitFor(() => {
    expect(app.info.mock.calls.length).toBeGreaterThan(asked);
  });
  expect(panel.getByRole("status")).toHaveTextContent("Stopped");
  expect(panel.getByRole("alert")).toHaveTextContent(
    "Node stopped, but it may start again when you reopen Croffle.",
  );
});

it("can stop while editing access without submitting the changes", async () => {
  const user = userEvent.setup();
  const panel = open({ ...STOPPED, state: "ready" });
  await user.click(await panel.findByRole("button", { name: "Change access" }));
  await user.click(panel.getByRole("checkbox", { name: "Shell" }));
  await user.click(panel.getByRole("button", { name: "Stop node" }));
  expect(app.run.mock.calls).toEqual([["computer_stop", undefined]]);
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
