import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { settingsRevisions } from "./revisions";
import { SettingsDialog } from "./SettingsDialog";
import { TelemetryNotice } from "./TelemetryNotice";
import { useTelemetry } from "./useTelemetry";

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-tests-only";
const GOOD_CODE = "fake-one-use-code";

interface Call {
  method: string;
  path: string;
  body: unknown;
}

/** An in-memory engine for the telemetry and OLLO routes. */
const server = {
  telemetry: null as {
    enabled: boolean;
    asked: boolean;
    configured: boolean;
  } | null,
  hosted: null as { configured: boolean; logged_in: boolean } | null,
  /** Settled before a telemetry choice is answered, when set. */
  hold: null as Promise<void> | null,
  calls: [] as Call[],
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  const headers = new Headers(init.headers);
  if (headers.get("Authorization") !== `Bearer ${KEY}` || path.includes(KEY)) {
    return json(401, { error: "unauthorized" });
  }
  const method = init.method ?? "GET";
  // The app only sends JSON objects.
  const body =
    typeof init.body === "string"
      ? (JSON.parse(init.body) as Record<string, unknown>)
      : null;
  server.calls.push({ method, path, body });
  const route = `${method} ${path}`;
  if (route.includes("/api/telemetry") && server.telemetry === null) {
    return new Response("Not Found", { status: 404 });
  }
  if (route.includes("/api/hosted") && server.hosted === null) {
    return new Response("Not Found", { status: 404 });
  }
  const telemetry = server.telemetry ?? {
    enabled: false,
    asked: false,
    configured: false,
  };
  const hosted = server.hosted ?? { configured: false, logged_in: false };
  switch (route) {
    case "GET /api/telemetry":
      return json(200, telemetry);
    case "POST /api/telemetry": {
      await server.hold;
      if (body?.["first"] !== true || !telemetry.asked) {
        server.telemetry = {
          ...telemetry,
          enabled: body?.["enabled"] === true,
          asked: true,
        };
      }
      return json(200, server.telemetry);
    }
    case "POST /api/telemetry/report":
      return json(200, { sent: telemetry.enabled });
    case "GET /api/hosted":
      return json(200, hosted);
    case "POST /api/hosted/login":
      if (body?.["code"] !== GOOD_CODE) {
        return json(403, { error: "forbidden" });
      }
      server.hosted = { ...hosted, logged_in: true };
      return json(200, server.hosted);
    case "POST /api/hosted/logout":
      server.hosted = { ...hosted, logged_in: false };
      return json(200, server.hosted);
    default:
      return json(404, { error: "not_found" });
  }
}

function reports(): unknown[] {
  return server.calls
    .filter((call) => call.path === "/api/telemetry/report")
    .map((call) => call.body);
}

function choices(): unknown[] {
  return server.calls
    .filter((call) => call.method === "POST" && call.path === "/api/telemetry")
    .map((call) => call.body);
}

function crash() {
  act(() => {
    window.dispatchEvent(
      new ErrorEvent("error", { message: "secret detail at line 7" }),
    );
    window.dispatchEvent(new Event("unhandledrejection"));
  });
}

function Harness({ revision = 0n }: { readonly revision?: bigint }) {
  const telemetry = useTelemetry(KEY, true, revision);
  return (
    <>
      <TelemetryNotice telemetry={telemetry} />
      <SettingsDialog
        telemetry={telemetry}
        engineKey={KEY}
        bots={[]}
        aiRevision={0n}
      />
    </>
  );
}

function question() {
  return screen.findByRole("region", {
    name: "Share usage and crash reports?",
  });
}

beforeEach(() => {
  server.telemetry = { enabled: true, asked: false, configured: true };
  server.hosted = { configured: false, logged_in: false };
  server.hold = null;
  server.calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => handle(path, init)),
  );
});

describe("first-use question", () => {
  it("starts checked and reports nothing before the answer", async () => {
    render(<Harness />);

    const notice = await question();
    expect(
      within(notice).getByRole("checkbox", {
        name: "Send usage and crash reports",
      }),
    ).toBeChecked();
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([]);
  });

  it("keeps reports on, then sends only fixed kinds", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.click(
      within(await question()).getByRole("button", { name: "Save choice" }),
    );

    expect(choices()).toEqual([{ enabled: true, first: true }]);
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }]);
    });
    expect(
      screen.queryByRole("region", { name: "Share usage and crash reports?" }),
    ).not.toBeInTheDocument();

    crash();
    crash();
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }, { kind: "app_crash" }]);
    });
    expect(JSON.stringify(server.calls)).not.toContain("secret");
  });

  it("opts out without sending anything", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    const notice = await question();
    await user.click(within(notice).getByRole("checkbox"));
    await user.click(
      within(notice).getByRole("button", { name: "Save choice" }),
    );

    expect(choices()).toEqual([{ enabled: false, first: true }]);
    await waitFor(() => {
      expect(
        screen.queryByRole("region", {
          name: "Share usage and crash reports?",
        }),
      ).not.toBeInTheDocument();
    });
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([]);
  });

  it("never overrides an answer another device gave meanwhile", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    const notice = await question();
    server.telemetry = { enabled: false, asked: true, configured: true };
    await user.click(
      within(notice).getByRole("button", { name: "Save choice" }),
    );

    await waitFor(() => {
      expect(
        screen.queryByRole("region", {
          name: "Share usage and crash reports?",
        }),
      ).not.toBeInTheDocument();
    });
    expect(server.telemetry).toEqual({
      enabled: false,
      asked: true,
      configured: true,
    });
    await user.click(screen.getByRole("button", { name: "Settings" }));
    expect(
      await screen.findByRole("checkbox", {
        name: "Send usage and crash reports",
      }),
    ).not.toBeChecked();
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([]);
  });

  it("stays out of the way when the engine has no telemetry routes", async () => {
    server.telemetry = null;
    server.hosted = null;
    const user = userEvent.setup();
    render(<Harness />);

    await user.click(screen.getByRole("button", { name: "Settings" }));

    const dialog = await screen.findByRole("dialog", { name: "Settings" });
    expect(
      await within(dialog).findByText(
        "Not available from this engine. Nothing is sent.",
      ),
    ).toBeInTheDocument();
    expect(
      await within(dialog).findByText("Not available from this engine."),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("region", { name: "Share usage and crash reports?" }),
    ).not.toBeInTheDocument();
    crash();
    expect(reports()).toEqual([]);
  });
});

describe("settings", () => {
  it("stops crash reports at once when opting out later", async () => {
    server.telemetry = { enabled: true, asked: true, configured: true };
    const user = userEvent.setup();
    render(<Harness />);
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }]);
    });

    let release: () => void = () => undefined;
    server.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    await user.click(screen.getByRole("button", { name: "Settings" }));
    const toggle = await screen.findByRole("checkbox", {
      name: "Send usage and crash reports",
    });
    await waitFor(() => {
      expect(toggle).toBeChecked();
    });
    await user.click(toggle);

    // The engine has not answered yet.
    expect(toggle).not.toBeChecked();
    crash();
    release();
    await waitFor(() => {
      expect(choices()).toEqual([{ enabled: false }]);
    });
    expect(server.telemetry).toMatchObject({ enabled: false });
    expect(reports()).toEqual([{ kind: "app_open" }]);
  });

  it("follows an opt-out from another tab", async () => {
    server.telemetry = { enabled: true, asked: true, configured: true };
    render(<Harness />);
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }]);
    });

    server.telemetry = { enabled: false, asked: true, configured: true };
    const other = new BroadcastChannel("croffle-telemetry");
    other.postMessage(false);
    other.close();
    await waitFor(() => {
      expect(
        server.calls.filter((call) => call.path === "/api/telemetry"),
      ).toHaveLength(2);
    });
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([{ kind: "app_open" }]);
  });

  it("follows an opt-out from another device", async () => {
    server.telemetry = { enabled: true, asked: true, configured: true };
    const { rerender } = render(<Harness />);
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }]);
    });

    server.telemetry = { enabled: false, asked: true, configured: true };
    rerender(<Harness revision={9n} />);
    await waitFor(() => {
      expect(
        server.calls.filter((call) => call.path === "/api/telemetry"),
      ).toHaveLength(2);
    });
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([{ kind: "app_open" }]);
  });

  it("logs in to OLLO with a masked one-use code and logs out", async () => {
    server.hosted = { configured: true, logged_in: false };
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(screen.getByRole("button", { name: "Settings" }));

    const field = await screen.findByLabelText("One-time code");
    expect(field).toHaveAttribute("type", "password");
    expect(field).toHaveAttribute("autocomplete", "off");

    await user.type(field, "not a code");
    await user.click(screen.getByRole("button", { name: "Log in" }));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Enter the code exactly as shown",
    );
    expect(field).toHaveValue("");

    await user.type(field, "fake-rejected-code");
    await user.click(screen.getByRole("button", { name: "Log in" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The code was rejected.",
    );
    expect(field).toHaveValue("");

    await user.type(field, GOOD_CODE);
    await user.click(screen.getByRole("button", { name: "Log in" }));
    expect(await screen.findByText(/^Logged in\./u)).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(GOOD_CODE);

    await user.click(screen.getByRole("button", { name: "Log out" }));
    expect(await screen.findByLabelText("One-time code")).toHaveValue("");
    expect(
      server.calls
        .filter((call) => call.path.startsWith("/api/hosted/"))
        .map((call) => call.body),
    ).toEqual([{ code: "fake-rejected-code" }, { code: GOOD_CODE }, {}]);
  });

  it("tracks the newest telemetry, AI setting, and AI run changes", () => {
    const event = (cursor: bigint, kind: string, text: string) =>
      create(EventSchema, { cursor, kind, text, actorId: 1n });

    expect(
      settingsRevisions([
        event(1n, "settings_changed", "telemetry"),
        event(2n, "settings_changed", "bot.4.ai"),
        event(3n, "settings_changed", "channels"),
        event(4n, "user", "telemetry"),
        event(5n, "settings_changed", "ai.default"),
        event(6n, "settings_changed", "bot.x.ai"),
        event(7n, "ai_failed", "unauthorized"),
        event(8n, "ai_fallback", "claude:4"),
        event(9n, "assistant", "ai_failed"),
      ]),
    ).toEqual({ telemetry: 1n, ai: 5n, aiRuns: 8n });
    expect(settingsRevisions([])).toEqual({
      telemetry: 0n,
      ai: 0n,
      aiRuns: 0n,
    });
  });

  it("explains an engine without OLLO", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(screen.getByRole("button", { name: "Settings" }));

    expect(
      await screen.findByText(
        "Not set up on this engine. croffle works fully without it.",
      ),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText("One-time code")).not.toBeInTheDocument();
  });
});
