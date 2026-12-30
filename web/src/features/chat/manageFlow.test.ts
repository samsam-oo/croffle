import { invoke, isTauri } from "@tauri-apps/api/core";
import { waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { changed } from "../connection/changes";
import type { ManageOp } from "./manage";
import { forgetManageFlows, manageFlow, ManageFlow } from "./manageFlow";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: vi.fn(() => false),
}));

type ResponseBody = Record<string, unknown>;

const SERVER_ID = "0f".repeat(16);
const OTHER_ID = "1e".repeat(16);
const SIGN_IN_URL = "https://login.example.com/authorize?state=made-up";
const KEY = "test-key";
const APPROVAL_ID = 41n;
const flows: ManageFlow[] = [];

let calls: { path: string; method: string; body: ResponseBody }[];
/** What `GET /api/mcp` answers. */
let registered: () => Promise<Response>;
let signIns: ResponseBody;
let signInsStatus: number;
let signInsError: string;
let approvalStatus: number;
let approvalError: string;
let approvalPrivate: ResponseBody;
let reviewedRequest: ResponseBody;

function answer(status: number, body: ResponseBody): Response {
  return new Response(JSON.stringify(body), { status });
}

function requestBody(op: ManageOp, action: string): ResponseBody {
  return { op, body: { op: action, id: SERVER_ID } };
}

function flowFor(op: ManageOp): ManageFlow {
  const flow = new ManageFlow(KEY, APPROVAL_ID, op);
  flows.push(flow);
  flow.load();
  return flow;
}

/** The flow of a reviewed MCP sign-in, or of another request. */
async function readyFlow(op: ManageOp = "change_mcp_oauth") {
  const flow = flowFor(op);
  await waitFor(() => {
    expect(flow.snapshot().step).toBe("ready");
  });
  return flow;
}

function registration(id: string, name: string, change: ResponseBody = {}) {
  return {
    id,
    name,
    url: `https://${name.toLowerCase()}.example.com/mcp`,
    bot_ids: null,
    ...change,
  };
}

/** The engine knows these servers. */
function register(...servers: ResponseBody[]) {
  registered = () => Promise.resolve(answer(200, { servers }));
}

/** What the engine tells about the sign-in from now on. */
function signInIs(pending: boolean, outcome: string | null) {
  signIns["servers"] = [{ id: SERVER_ID, status: "none", pending, outcome }];
}

/** This page runs in an app that signs in to MCP servers itself. */
function inApp() {
  vi.mocked(isTauri).mockReturnValue(true);
  document.documentElement.dataset["croffleMcp"] = "true";
}

/** The approvals and MCP sign-in changes this page itself sent. */
function sent(action: string) {
  return calls.filter(
    ({ body }) => body["action"] === action || body["op"] === action,
  );
}

const statusReads = () =>
  calls.filter(
    ({ path, method }) => path === "/api/mcp/oauth" && method === "GET",
  );

/** Delivers the next scoped sign-in invalidation. */
async function nextStatus() {
  changed(KEY, [RpcMethod.MCP_OAUTH_GET]);
  await vi.advanceTimersByTimeAsync(0);
}

async function approveFailedFlow(
  op: ManageOp = "change_mcp_oauth",
  action = "start",
): Promise<ManageFlow> {
  reviewedRequest = requestBody(op, action);
  const flow = await readyFlow(op);
  await expect(flow.approve({}, [])).resolves.toBe(false);
  await waitFor(() => {
    expect(flow.snapshot().step).toBe("ready");
  });
  return flow;
}

beforeEach(() => {
  calls = [];
  signIns = {
    enabled: true,
    redirect_uri: "https://engine.example.com/api/mcp/oauth/callback",
    servers: [{ id: SERVER_ID, status: "none", pending: false, outcome: null }],
  };
  signInsStatus = 200;
  signInsError = "unavailable";
  approvalStatus = 403;
  approvalError = "forbidden";
  approvalPrivate = {};
  registered = () => Promise.resolve(answer(503, { error: "unavailable" }));
  vi.mocked(invoke).mockReset();
  reviewedRequest = requestBody("change_mcp_oauth", "start");
  vi.mocked(isTauri).mockReturnValue(false);
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
      const path =
        typeof input === "string"
          ? input
          : input instanceof URL
            ? input.href
            : input.url;
      const method = init?.method ?? "GET";
      const body =
        typeof init?.body === "string"
          ? (JSON.parse(init.body) as ResponseBody)
          : {};
      calls.push({ path, method, body });
      if (path === "/api/mcp" && method === "GET") {
        return registered();
      }
      if (path === "/api/manage" && method === "POST") {
        if (body["action"] === "review") {
          return Promise.resolve(
            answer(200, { request: reviewedRequest, fields: [] }),
          );
        }
        return Promise.resolve(
          approvalStatus === 200
            ? answer(200, { ok: true, private: approvalPrivate })
            : answer(approvalStatus, { error: approvalError }),
        );
      }
      if (path === "/api/mcp/oauth" && method === "GET") {
        return Promise.resolve(
          answer(signInsStatus, { error: signInsError, ...signIns }),
        );
      }
      if (path === "/api/mcp/oauth" && body["op"] === "cancel") {
        return Promise.resolve(answer(200, { ok: true }));
      }
      return Promise.resolve(answer(404, { error: "not_found" }));
    }),
  );
});

afterEach(() => {
  for (const flow of flows) flow.discard();
  flows.length = 0;
  forgetManageFlows("");
  vi.useRealTimers();
  delete document.documentElement.dataset["croffleMcp"];
  vi.unstubAllGlobals();
});

describe("MCP sign-in approval failures", () => {
  it("explains how to make a callback URL when the live status has none", async () => {
    signIns["redirect_uri"] = null;
    const flow = await approveFailedFlow();

    expect(flow.snapshot().problem).toBe(
      "Open Croffle over HTTPS or use localhost on the engine computer.",
    );
    expect(calls.filter(({ path }) => path === "/api/mcp/oauth")).toHaveLength(
      1,
    );
  });

  it("identifies endpoint policy when a callback URL is available", async () => {
    const flow = await approveFailedFlow();

    expect(flow.snapshot().problem).toBe(
      "The engine blocked a sign-in address. Check the allowed OAuth endpoints.",
    );
  });

  it("does not diagnose unknown servers, lost authorization, native windows, or other operations", async () => {
    signIns["servers"] = [];
    const unknown = await approveFailedFlow();
    expect(unknown.snapshot().problem).toBe(
      "Not allowed, or the provider refused it.",
    );

    signInsStatus = 401;
    signInsError = "unauthorized";
    const unauthorized = await approveFailedFlow();
    expect(unauthorized.snapshot().problem).toBe(
      "This device is no longer authorized.",
    );

    vi.mocked(isTauri).mockReturnValue(true);
    const native = await approveFailedFlow();
    expect(native.snapshot().problem).toContain("needs a web browser");

    vi.mocked(isTauri).mockReturnValue(false);
    const other = await approveFailedFlow("change_mcp_oauth", "cancel");
    expect(other.snapshot().problem).toBe(
      "Not allowed, or the provider refused it.",
    );
  });

  it("does not make a diagnostic read for a non-forbidden failure", async () => {
    approvalStatus = 503;
    approvalError = "unavailable";
    const flow = await approveFailedFlow();

    expect(flow.snapshot().problem).toBe(
      "The engine or the provider could not finish it.",
    );
    expect(calls.some(({ path }) => path === "/api/mcp/oauth")).toBe(false);
  });
});

describe("the server an MCP sign-in is for", () => {
  it("is the registered one with the requested ID, as it is now", async () => {
    register(
      registration(OTHER_ID, "Decoy"),
      registration(SERVER_ID, "Tracker"),
    );
    // What the bot calls it is not what it is.
    reviewedRequest = {
      op: "change_mcp_oauth",
      body: { op: "start", id: SERVER_ID, scope: "read", name: "Decoy" },
    };
    const flow = await readyFlow();

    expect(flow.snapshot().review).toMatchObject({
      mcpServer: { name: "Tracker", url: "https://tracker.example.com/mcp" },
      exact: reviewedRequest,
    });

    register(registration(SERVER_ID, "Issues"));
    flow.load();
    await waitFor(() => {
      expect(sent("review")).toHaveLength(2);
      expect(flow.snapshot().step).toBe("ready");
    });
    expect(flow.snapshot().review?.mcpServer?.name).toBe("Issues");
  });

  it("is shown again instead of approved when it was changed meanwhile", async () => {
    approvalStatus = 200;
    approvalPrivate = { url: SIGN_IN_URL };
    register(registration(SERVER_ID, "Tracker"));
    const flow = await readyFlow();
    register(
      registration(SERVER_ID, "Tracker", {
        url: "https://new.example.com/mcp",
      }),
    );
    await expect(flow.approve({}, [])).resolves.toBe(false);
    expect(sent("approve")).toHaveLength(0);
    expect(flow.snapshot()).toMatchObject({
      step: "ready",
      review: { mcpServer: { url: "https://new.example.com/mcp" } },
      problem: expect.stringContaining("was changed") as unknown,
    });
    await expect(flow.approve({}, [])).resolves.toBe(true);
    expect(sent("approve")).toHaveLength(1);
  });

  it.each([
    ["is not registered", [registration(OTHER_ID, "Decoy")]],
    [
      "is called by a node",
      [registration(SERVER_ID, "Tracker", { node_id: 4 })],
    ],
    [
      "is a command on a node",
      [
        {
          id: SERVER_ID,
          name: "Tracker",
          bot_ids: null,
          node_id: 4,
          stdio: { command: "npx", args: [] },
        },
      ],
    ],
  ])("stays unknown when it %s", async (_, servers) => {
    register(...servers);
    const flow = await readyFlow();
    expect(flow.snapshot().review?.mcpServer).toBeNull();
  });

  it("does not keep a request from its decision when the engine cannot tell", async () => {
    const refused = await readyFlow();
    expect(refused.snapshot().review?.mcpServer).toBeNull();

    vi.useFakeTimers({ shouldAdvanceTime: true });
    registered = () => new Promise<Response>(() => undefined);
    const silent = flowFor("change_mcp_oauth");
    await waitFor(() => {
      expect(calls.filter(({ path }) => path === "/api/mcp")).toHaveLength(2);
    });
    expect(silent.snapshot().step).toBe("loading");
    await vi.advanceTimersByTimeAsync(5000);
    expect(silent.snapshot()).toMatchObject({
      step: "ready",
      review: { mcpServer: null },
    });
  });

  it("is only looked up for a request to sign in", async () => {
    reviewedRequest = requestBody("change_mcp_oauth", "cancel");
    await readyFlow();
    reviewedRequest = { op: "bots" };
    await readyFlow("bots");
    expect(calls.map(({ path }) => path)).toEqual([
      "/api/manage",
      "/api/manage",
    ]);
  });
});

describe("an approved MCP sign-in", () => {
  it("drops a private link answered while another pairing took over", async () => {
    approvalStatus = 200;
    approvalPrivate = { url: SIGN_IN_URL };
    const flow = manageFlow(KEY, APPROVAL_ID, "change_mcp_oauth");
    flow.load();
    await waitFor(() => {
      expect(flow.snapshot().step).toBe("ready");
    });
    const approval = flow.approve({}, []);
    forgetManageFlows("new-pairing");
    await expect(approval).resolves.toBe(false);
    expect(flow.snapshot().follow).toBeNull();
    expect(statusReads()).toEqual([]);
  });

  it("gives a browser the page to open and never asks an app", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    approvalStatus = 200;
    approvalPrivate = { url: SIGN_IN_URL };
    signInIs(true, null);
    const flow = await readyFlow();

    await expect(flow.approve({}, [])).resolves.toBe(true);
    expect(flow.snapshot().follow).toMatchObject({
      kind: "mcp",
      state: "waiting",
      url: SIGN_IN_URL,
    });
    expect(sent("approve")).toHaveLength(1);

    signInIs(false, "connected");
    await nextStatus();
    expect(flow.snapshot().follow).toMatchObject({ state: "done", url: null });
    expect(invoke).not.toHaveBeenCalled();
  });

  it("is approved by the app alone, once, and followed until it ends", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    inApp();
    let opened: () => void = () => undefined;
    vi.mocked(invoke).mockReturnValue(
      new Promise<void>((resolve) => {
        opened = resolve;
      }),
    );
    signInIs(true, null);
    // The approved request already holds these: the app is not told them.
    reviewedRequest = {
      op: "change_mcp_oauth",
      body: { op: "start", id: SERVER_ID, client_id: "app", scope: "read" },
    };
    const flow = await readyFlow();

    const first = flow.approve({}, []);
    await expect(flow.approve({}, [])).resolves.toBe(false);
    expect(flow.snapshot().step).toBe("sending");
    expect(statusReads()).toHaveLength(0);
    opened();
    await expect(first).resolves.toBe(true);

    expect(invoke).toHaveBeenCalledExactlyOnceWith("mcp_sign_in", {
      request: { id: SERVER_ID, approval_id: String(APPROVAL_ID) },
    });
    expect(sent("approve")).toHaveLength(0);
    expect(sent("start")).toHaveLength(0);
    expect(flow.snapshot()).toMatchObject({
      step: "done",
      note: null,
      follow: { kind: "mcp", state: "waiting", url: null },
    });

    await nextStatus();
    expect(statusReads()).toHaveLength(2);
    expect(flow.snapshot().follow?.state).toBe("waiting");

    signInIs(false, "connected");
    await nextStatus();
    expect(flow.snapshot().follow?.state).toBe("done");

    // Nothing is asked any more, nor approved again.
    const reads = statusReads().length;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(statusReads()).toHaveLength(reads);
    await expect(flow.approve({}, [])).resolves.toBe(false);
    expect(invoke).toHaveBeenCalledOnce();
  });

  it("stops on the engine and in the app when it is cancelled", async () => {
    inApp();
    signInIs(true, null);
    const flow = await readyFlow();
    await flow.approve({}, []);
    await flow.stop();

    expect(flow.snapshot().follow).toMatchObject({
      state: "stopped",
      problem: null,
    });
    expect(sent("cancel").map(({ body }) => body)).toEqual([
      { op: "cancel", id: SERVER_ID },
    ]);
    expect(vi.mocked(invoke).mock.calls.slice(1)).toEqual([
      ["cancel_mcp_sign_in", { id: SERVER_ID }],
    ]);
  });

  it("ends when the app could not open the browser, as it cannot be approved again", async () => {
    inApp();
    vi.mocked(invoke).mockRejectedValueOnce("open_failed");
    signInIs(true, null);
    const flow = await readyFlow();

    await expect(flow.approve({}, [])).resolves.toBe(true);
    expect(flow.snapshot()).toMatchObject({
      step: "done",
      follow: { kind: "mcp", state: "failed", url: null },
    });
    expect(flow.snapshot().follow?.problem).toContain(
      "Could not open a browser",
    );
    await waitFor(() => {
      expect(sent("cancel")).toHaveLength(1);
    });
    expect(sent("approve")).toHaveLength(0);
    expect(sent("review")).toHaveLength(1);
    expect(statusReads()).toHaveLength(0);
  });

  it("reads the request again when the app refuses or gives no known answer", async () => {
    inApp();
    const flow = await readyFlow();
    for (const [refusal, problem] of [
      ["limited", "too many requests"],
      ["what?", "may have run"],
    ] as const) {
      vi.mocked(invoke).mockRejectedValueOnce(refusal);
      await expect(flow.approve({}, [])).resolves.toBe(false);
      expect(flow.snapshot()).toMatchObject({ step: "ready", follow: null });
      expect(flow.snapshot().problem).toContain(problem);
    }
    expect(sent("review")).toHaveLength(3);
    expect(sent("approve")).toHaveLength(0);
  });

  it("does not send the user of the app to a browser when it is forbidden", async () => {
    inApp();
    // Only a browser needs the engine's own callback address.
    signIns["redirect_uri"] = null;
    vi.mocked(invoke).mockRejectedValueOnce("forbidden");
    const flow = await approveFailedFlow();
    expect(flow.snapshot().problem).toBe(
      "The engine blocked a sign-in address. Check the allowed OAuth endpoints.",
    );
  });
});
