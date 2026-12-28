import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Engine, NodeInfo } from "../connection";
import { AddNode } from "./AddNode";
import { INVITE_LIFETIME_MS, isLoopback } from "./invite";

/** Not real secrets; fabricated so leaks into the page are easy to spot. */
const KEY = "0123456789abcdef".repeat(4);
const TOKEN = "fedcba98".repeat(8);
const ORIGIN = window.location.origin;

interface Call {
  path: string;
  method: string;
  authorization: string | null;
  body: unknown;
}

let calls: Call[];
let reply: () => Response;

function tokenReply(): Response {
  return new Response(JSON.stringify({ token: TOKEN }), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

function fakeEngine(nodes: readonly NodeInfo[] = []): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 1n,
    key: KEY,
    bots: [],
    nodes,
    defaultBrowser: false,
    devices: [],
    events: [],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
  };
}

function setSecure(secure: boolean) {
  Object.defineProperty(window, "isSecureContext", {
    configurable: true,
    value: secure,
  });
}

beforeEach(() => {
  calls = [];
  reply = tokenReply;
  setSecure(true);
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => {
      calls.push({
        path,
        method: init.method ?? "GET",
        authorization: new Headers(init.headers).get("Authorization"),
        body: typeof init.body === "string" ? JSON.parse(init.body) : null,
      });
      return Promise.resolve(reply());
    }),
  );
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

async function openDialog(user: UserEvent) {
  await user.click(screen.getByRole("button", { name: "Add node" }));
  return screen.findByRole("dialog", { name: "Add node" });
}

function commands(dialog: HTMLElement): string[] {
  return within(dialog)
    .getAllByRole("group")
    .flatMap((group) =>
      Array.from(group.querySelectorAll("code"), (code) => code.textContent),
    );
}

describe("Add node", () => {
  it("issues a one-time link and copies it, never into the page or a command", async () => {
    const user = userEvent.setup();
    render(<AddNode engine={fakeEngine()} />);
    const dialog = await openDialog(user);
    const copyLink = within(dialog).getByRole("button", { name: "Copy link" });
    await waitFor(() => {
      expect(copyLink).toBeEnabled();
    });
    expect(calls).toEqual([
      {
        path: "/api/nodes/pair",
        method: "POST",
        authorization: `Bearer ${KEY}`,
        body: {},
      },
    ]);

    for (const os of ["Linux", "macOS", "Windows"]) {
      await user.click(within(dialog).getByRole("button", { name: os }));
      for (const method of ["Clipboard", "Terminal prompt"]) {
        await user.click(within(dialog).getByRole("button", { name: method }));
        for (const command of commands(dialog)) {
          expect(command).not.toContain(TOKEN);
          expect(command).not.toContain("pair=");
          expect(command).not.toContain(ORIGIN);
        }
      }
    }
    expect(document.body.innerHTML).not.toContain(TOKEN);

    await user.click(copyLink);
    await expect(navigator.clipboard.readText()).resolves.toBe(
      `${ORIGIN}/#pair=${TOKEN}`,
    );
    expect(within(dialog).getByRole("status")).toHaveTextContent("Link copied");

    await user.click(within(dialog).getByRole("button", { name: "Done" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await openDialog(user);
    await waitFor(() => {
      expect(calls).toHaveLength(2);
    });
  });

  it("shows install and pair lines that read the link from stdin", async () => {
    const user = userEvent.setup();
    render(<AddNode engine={fakeEngine()} />);
    const dialog = await openDialog(user);

    await user.click(within(dialog).getByRole("button", { name: "macOS" }));
    await user.click(within(dialog).getByRole("button", { name: "Clipboard" }));
    const install = within(dialog).getByRole("group", {
      name: "Install and pair",
    });
    expect(install).toHaveTextContent(
      "MACOSX_DEPLOYMENT_TARGET=14.0 cargo install --locked --path node && pbpaste | CROFFLE_CUA_DRIVER= croffle pair",
    );
    await user.click(
      within(dialog).getByRole("button", { name: "Terminal prompt" }),
    );
    expect(install).toHaveTextContent(
      "MACOSX_DEPLOYMENT_TARGET=14.0 cargo install --locked --path node && CROFFLE_CUA_DRIVER= croffle pair",
    );

    // Only macOS builds get the deployment target.
    await user.click(within(dialog).getByRole("button", { name: "Linux" }));
    expect(
      within(install).getByText(
        "cargo install --locked --path node && croffle pair",
        { selector: "code" },
      ),
    ).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Clipboard" }));
    await user.click(
      within(install).getByRole("button", { name: "Copy command" }),
    );
    await expect(navigator.clipboard.readText()).resolves.toBe(
      "cargo install --locked --path node && { wl-paste --no-newline 2>/dev/null || xclip -selection clipboard -o 2>/dev/null || xsel --clipboard --output; } | croffle pair",
    );

    await user.click(within(dialog).getByRole("button", { name: "Windows" }));
    expect(
      within(install).getByText(
        "cargo install --locked --path node; if ($?) { Get-Clipboard | croffle pair }",
        { selector: "code" },
      ),
    ).toBeInTheDocument();
    await user.click(
      within(dialog).getByRole("button", { name: "Terminal prompt" }),
    );
    expect(install).toHaveTextContent(
      "cargo install --locked --path node; if ($?) { croffle pair }",
    );
    expect(
      within(
        within(dialog).getByRole("group", {
          name: "Pair only (already installed)",
        }),
      ).getByText("croffle pair", { selector: "code" }),
    ).toBeInTheDocument();
  });

  it("says pairing keeps the node running in the background and how to avoid it", async () => {
    const user = userEvent.setup();
    render(<AddNode engine={fakeEngine()} />);
    const dialog = await openDialog(user);

    for (const [os, run, when] of [
      ["Linux", "croffle run", "that computer starts, even before you sign in"],
      [
        "macOS",
        "CROFFLE_CUA_DRIVER= croffle run",
        "you sign in to that computer",
      ],
      ["Windows", "croffle run", "you sign in to that computer"],
    ] as const) {
      await user.click(within(dialog).getByRole("button", { name: os }));
      expect(dialog).toHaveTextContent(
        `runs in the background and starts again when ${when}. To run it only in the terminal, use croffle pair --no-daemon, then ${run}.`,
      );
    }
  });

  it("keeps AI screen control off unless chosen, and only offers it on macOS", async () => {
    const user = userEvent.setup();
    render(<AddNode engine={fakeEngine()} />);
    const dialog = await openDialog(user);

    await user.click(within(dialog).getByRole("button", { name: "macOS" }));
    const choice = within(dialog).getByRole("group", {
      name: "AI screen control",
    });
    expect(within(choice).getByRole("button", { name: "Off" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    // Pairing saves the shell's settings for the background service, and a
    // driver path left there cannot turn AI control on.
    for (const [method, pair] of [
      ["Clipboard", "pbpaste | CROFFLE_CUA_DRIVER= croffle pair"],
      ["Terminal prompt", "CROFFLE_CUA_DRIVER= croffle pair"],
    ] as const) {
      await user.click(within(dialog).getByRole("button", { name: method }));
      expect(
        within(
          within(dialog).getByRole("group", {
            name: "Pair only (already installed)",
          }),
        ).getByText(pair, { selector: "code" }),
      ).toBeInTheDocument();
    }
    expect(dialog).not.toHaveTextContent(/send them to its provider/);
    expect(dialog).not.toHaveTextContent(/Cua ?Driver|--computer-use/);

    for (const os of ["Linux", "Windows"]) {
      await user.click(within(dialog).getByRole("button", { name: os }));
      expect(
        within(dialog).queryByRole("group", { name: "AI screen control" }),
      ).not.toBeInTheDocument();
      expect(dialog).not.toHaveTextContent("CROFFLE_CUA_DRIVER");
    }
  });

  it("pairs the expanded Mac bundle from its own folder when AI control is chosen", async () => {
    const user = userEvent.setup();
    render(<AddNode engine={fakeEngine()} />);
    const dialog = await openDialog(user);

    await user.click(within(dialog).getByRole("button", { name: "macOS" }));
    await user.click(within(dialog).getByRole("button", { name: "Clipboard" }));
    const choice = within(dialog).getByRole("group", {
      name: "AI screen control",
    });
    const on = within(choice).getByRole("button", {
      name: "Let AI see and control this Mac",
    });
    await user.click(on);
    expect(on).toHaveAttribute("aria-pressed", "true");
    const pair = within(dialog).getByRole("group", {
      name: "Pair (first time only)",
    });
    // The choice comes first because it changes the pairing line.
    expect(
      choice.compareDocumentPosition(pair) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      within(pair).getByText("pbpaste | ./croffle pair --computer-use", {
        selector: "code",
      }),
    ).toBeInTheDocument();
    await user.click(
      within(dialog).getByRole("button", { name: "Terminal prompt" }),
    );
    expect(
      within(pair).getByText("./croffle pair --computer-use", {
        selector: "code",
      }),
    ).toBeInTheDocument();
    // Nothing to install or build, and no app or node outside the bundle.
    for (const name of ["Install and pair", "Pair only (already installed)"]) {
      expect(
        within(dialog).queryByRole("group", { name }),
      ).not.toBeInTheDocument();
    }
    // Upstream's `permissions grant` opens the app in /Applications.
    expect(dialog).not.toHaveTextContent(
      /cargo|install-macos|\/Applications|checkout|permissions grant/,
    );
    expect(dialog).toHaveTextContent(
      /screenshots of everything on this Mac’s screen.*send them to its provider.*click and type anywhere on the desktop without asking/,
    );
    expect(dialog).toHaveTextContent(
      /runs in the background and starts again when you sign in to that Mac\..*keep the folder where it is/,
    );
    // The terminal-only lines name the plain croffle, not the bundled one.
    expect(dialog).not.toHaveTextContent("--no-daemon");
    expect(dialog).toHaveTextContent(
      /allow Accessibility and Screen & System Audio Recording for Cua Driver.*grant this node Screen/,
    );
    expect(within(dialog).queryAllByRole("link")).toEqual([]);
    for (const command of commands(dialog)) {
      expect(command).not.toContain("://");
      expect(command).not.toContain("pair=");
      expect(command).not.toContain("CROFFLE_CUA_DRIVER");
      expect(command).not.toContain("command -v");
    }

    const paired = within(dialog).getByRole("group", {
      name: "Already paired (no link needed)",
    });
    await user.click(
      within(paired).getByRole("button", { name: "Copy command" }),
    );
    await expect(navigator.clipboard.readText()).resolves.toBe(
      "./croffle daemon install --computer-use",
    );
    expect(within(dialog).getByRole("status")).toHaveTextContent(
      "Command copied. Paste it into the terminal and press Enter.",
    );

    // Turning it off restores the plain install line.
    await user.click(within(choice).getByRole("button", { name: "Off" }));
    expect(
      within(dialog).getByRole("group", { name: "Install and pair" }),
    ).toHaveTextContent(
      "MACOSX_DEPLOYMENT_TARGET=14.0 cargo install --locked --path node && CROFFLE_CUA_DRIVER= croffle pair",
    );

    // Other systems never get the driver.
    await user.click(on);
    await user.click(within(dialog).getByRole("button", { name: "Linux" }));
    expect(dialog).not.toHaveTextContent(
      /CROFFLE_CUA_DRIVER|cua-driver|Cua ?Driver|\.\/croffle|--computer-use/,
    );
  });

  it("drops an expired link and issues a new one on request", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<AddNode engine={fakeEngine()} />);
    const dialog = await openDialog(user);
    const copyLink = within(dialog).getByRole("button", { name: "Copy link" });
    await waitFor(() => {
      expect(copyLink).toBeEnabled();
    });

    await act(() => vi.advanceTimersByTimeAsync(INVITE_LIFETIME_MS));
    expect(within(dialog).getByText(/This link expired/)).toBeInTheDocument();
    expect(copyLink).toBeDisabled();

    await user.click(within(dialog).getByRole("button", { name: "New link" }));
    await waitFor(() => {
      expect(copyLink).toBeEnabled();
    });
    expect(calls).toHaveLength(2);
  });

  it("offers the link for manual copy where the page cannot use the clipboard", async () => {
    setSecure(false);
    const user = userEvent.setup();
    render(<AddNode engine={fakeEngine()} />);
    const dialog = await openDialog(user);
    expect(
      within(dialog).queryByRole("button", { name: "Copy link" }),
    ).not.toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Copy command" }),
    ).not.toBeInTheDocument();

    const show = within(dialog).getByRole("button", { name: "Show link" });
    await waitFor(() => {
      expect(show).toBeEnabled();
    });
    await user.click(show);
    expect(within(dialog).getByLabelText("Pairing link")).toHaveValue(
      `${ORIGIN}/#pair=${TOKEN}`,
    );

    await user.click(within(dialog).getByRole("button", { name: "Hide link" }));
    expect(document.body.innerHTML).not.toContain(TOKEN);
    await user.click(within(dialog).getByRole("button", { name: "Show link" }));
    expect(within(dialog).getByLabelText("Pairing link")).toHaveValue(
      `${ORIGIN}/#pair=${TOKEN}`,
    );

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(document.body.innerHTML).not.toContain(TOKEN);
  });

  it("drops the link once a new node pairs and points to approval", async () => {
    const user = userEvent.setup();
    const existing: NodeInfo = { id: 3, scopes: 7, online: true };
    const { rerender } = render(<AddNode engine={fakeEngine([existing])} />);
    const dialog = await openDialog(user);
    await user.click(within(dialog).getByRole("button", { name: "Clipboard" }));
    const show = within(dialog).getByRole("button", { name: "Show link" });
    await waitFor(() => {
      expect(show).toBeEnabled();
    });
    await user.click(show);

    rerender(
      <AddNode
        engine={fakeEngine([existing, { id: 9, scopes: 0, online: false }])}
      />,
    );
    expect(
      within(dialog).getByText(/node is paired and waits for approval/i),
    ).toBeInTheDocument();
    expect(dialog).not.toHaveTextContent(/node 9/i);
    expect(
      within(dialog).getByRole("button", { name: "Copy link" }),
    ).toBeDisabled();
    expect(document.body.innerHTML).not.toContain(TOKEN);
  });

  it("explains a refused request and lets the user retry", async () => {
    reply = () =>
      new Response(JSON.stringify({ error: "forbidden" }), { status: 403 });
    const user = userEvent.setup();
    render(<AddNode engine={fakeEngine()} />);
    const dialog = await openDialog(user);

    expect(
      await within(dialog).findByText(/This device may not add nodes/),
    ).toBeInTheDocument();
    reply = tokenReply;
    await user.click(within(dialog).getByRole("button", { name: "New link" }));
    await waitFor(() => {
      expect(
        within(dialog).getByRole("button", { name: "Copy link" }),
      ).toBeEnabled();
    });
  });

  it("refuses a reply that is not a 64-hex token", async () => {
    reply = () =>
      new Response(JSON.stringify({ token: "not-a-token" }), { status: 200 });
    const user = userEvent.setup();
    render(<AddNode engine={fakeEngine()} />);
    const dialog = await openDialog(user);

    expect(
      await within(dialog).findByText(/Could not create a link/),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "Copy link" }),
    ).toBeDisabled();
  });

  it("cannot be opened while the engine is offline", () => {
    render(<AddNode engine={{ ...fakeEngine(), status: "offline" }} />);
    expect(screen.getByRole("button", { name: "Add node" })).toBeDisabled();
  });
});

describe("isLoopback", () => {
  it("recognizes loopback hosts only", () => {
    for (const host of ["localhost", "app.localhost", "127.0.0.1", "[::1]"]) {
      expect(isLoopback(host), host).toBe(true);
    }
    for (const host of [
      "192.0.2.20",
      "engine.example.com",
      "127.example.com",
      "localhost.example.com",
    ]) {
      expect(isLoopback(host), host).toBe(false);
    }
  });
});
