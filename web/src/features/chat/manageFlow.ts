/**
 * One of the AI's `/manage` requests on the device that reviews it: reads the
 * exact request, sends the approval with what only the user may enter, and
 * follows what only this device gets back (a sign-in link, a code, or a
 * pairing token). All of it stays in page memory: a link, code, or token goes
 * as soon as it is used, stopped, or expired, and what the user entered is
 * never kept at all.
 */
import { isTauri } from "@tauri-apps/api/core";
import { POLL_MS } from "../ai/login";
import { official, signIn, submitCode, type Login } from "../ai/api";
import {
  RequestError,
  flag,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Json,
} from "../connection/http";
import { INVITE_LIFETIME_MS } from "../screen/invite";
import { PROVIDERS, type Provider } from "../settings/channels";
import { signInPage } from "../settings/integrations";
import { cancelSignIn, getServers, getSignIns, webUrl } from "../settings/mcp";
import { nativeMcp, startNativeMcp } from "../settings/nativeMcp";
import {
  bodyKind,
  manageFault,
  type ManageOp,
  type ManageRequest,
} from "./manage";
import { applyLocal } from "./manageLocal";

const ROUTE = "/api/manage";
/** Longest wait for the exact request; it is only read from memory. */
const REVIEW_LIMIT_MS = 15_000;
/** Longest wait for a server's name, which a request can do without. */
const SERVER_LIMIT_MS = 5_000;
/** How long the engine keeps a sign-in it started. */
const SIGN_IN_MS = 10 * 60_000;

/** What the user enters to approve a request; the bot never sees it. */
export type ManageField = "token" | "app_token" | "api_key" | "code";
export type ManageValues = Partial<Record<ManageField, string>>;

const FIELDS: readonly ManageField[] = [
  "token",
  "app_token",
  "api_key",
  "code",
];

/** The registered server an MCP sign-in is for, as the engine knows it. */
export interface ReviewedServer {
  readonly name: string;
  readonly url: string;
}

export interface Review {
  readonly request: ManageRequest;
  /** The same request with everything in it, only to be shown. */
  readonly exact: Json;
  readonly fields: readonly ManageField[];
  /** Whose credentials a `token` field takes; null without such a field. */
  readonly provider: Provider | null;
  /**
   * The server a requested MCP sign-in is for; null for any other request,
   * or when the engine did not tell. Never taken from the request itself.
   */
  readonly mcpServer: ReviewedServer | null;
}

interface Answer {
  readonly private: Readonly<Record<string, Json>>;
  readonly local: Json | undefined;
}

/**
 * What is left for the user to do after a request ran, and how it goes:
 * signing in to an AI account, an MCP server, or an app, or pairing a node.
 */
export interface Follow {
  readonly kind: "login" | "mcp" | "app" | "node";
  readonly state:
    "waiting" | "verifying" | "done" | "failed" | "stopped" | "expired";
  /**
   * The page to open; null for the other kinds, until it is known, or when
   * the app itself opened it in the system browser.
   */
  readonly url: string | null;
  readonly code: string | null;
  readonly token: string | null;
  /** The sign-in page shows a code that has to be entered here. */
  readonly pageCode: boolean;
  readonly problem: string | null;
  /** The nodes there were before; another one used the token. */
  readonly nodes: readonly number[];
}

export interface View {
  /**
   * `failed` could not read the request, which may still wait; `ended` tells
   * that it does not any more; `done` that the engine carried it out.
   */
  readonly step: "loading" | "ready" | "sending" | "failed" | "ended" | "done";
  /** The exact request, once read; only the server it is for may change. */
  readonly review: Review | null;
  /** Why it did not run, or why this page could not do its part. */
  readonly problem: string | null;
  /** What went wrong only after it was done. */
  readonly note: string | null;
  readonly follow: Follow | null;
}

const ENDED = "This request is no longer waiting for an answer.";
const UNREAD = "Could not load the exact request, so it cannot be approved.";
const UNANSWERED =
  "The engine did not answer. The request may have run, so check before you approve it again.";
const UNUSABLE =
  "The request ran, but the engine's answer has no link or code this app can use. Ask the bot to try again.";
const UNOPENED =
  "Approved, but the app could not open your browser. Set a default browser on this device, then sign in under Settings → Integrations → MCP servers or ask the bot again.";

/** The server a sign-in is for was edited while its card waited. */
const MOVED = "This server was changed after you were asked. Check it again.";

/** Whether `asked` starts signing in to an MCP server. */
function startsMcp(asked: ManageRequest): boolean {
  return asked.op === "change_mcp_oauth" && bodyKind(asked) === "start";
}

function review(value: Json, op: ManageOp): Review {
  const reply = record(value);
  const fields = record(reply["request"] ?? null);
  if (fields["op"] !== op) {
    throw invalid();
  }
  const { id: target, body, credentials } = fields;
  const needed = list(reply["fields"] ?? null, FIELDS.length).map((name) => {
    const field = FIELDS.find((known) => known === name);
    if (field === undefined) {
      throw invalid();
    }
    return field;
  });
  let provider: Provider | null = null;
  if (needed.includes("token")) {
    const named = record(record(body ?? null)["config"] ?? null)["provider"];
    provider =
      (Object.keys(PROVIDERS) as Provider[]).find((known) => known === named) ??
      null;
    if (provider === null) {
      throw invalid();
    }
  }
  return {
    request: {
      op,
      ...(target === undefined ? {} : { id: id(target) }),
      ...(body === undefined ? {} : { body: record(body) }),
      ...(credentials === undefined ? {} : { credentials: flag(credentials) }),
    },
    exact: fields,
    fields: needed,
    provider,
    mcpServer: null,
  };
}

/** Reads what the request `approvalId` exactly asks; changes nothing. */
async function reviewManage(
  key: string,
  approvalId: bigint,
  op: ManageOp,
): Promise<Review> {
  return review(
    await request(
      "POST",
      ROUTE,
      key,
      { approval_id: approvalId, action: "review" },
      undefined,
      REVIEW_LIMIT_MS,
    ),
    op,
  );
}

/**
 * The registered server with exactly this ID that the engine itself calls,
 * or null when there is none or the engine does not tell in time.
 */
async function reviewedServer(
  key: string,
  serverId: Json | undefined,
): Promise<ReviewedServer | null> {
  let timer: number | undefined;
  try {
    const servers = await Promise.race([
      getServers(key),
      new Promise<null>((resolve) => {
        timer = window.setTimeout(() => {
          resolve(null);
        }, SERVER_LIMIT_MS);
      }),
    ]);
    const server = servers?.find((known) => known.id === serverId);
    return server?.url === undefined || server.nodeId !== undefined
      ? null
      : { name: server.name, url: server.url };
  } catch {
    return null;
  } finally {
    window.clearTimeout(timer);
  }
}

/** Approves a request once and answers when the engine carried it out. */
async function approveManage(
  key: string,
  approvalId: bigint,
  values: ManageValues,
): Promise<Answer> {
  const reply = record(
    await request("POST", ROUTE, key, {
      approval_id: approvalId,
      action: "approve",
      values: { ...values },
    }),
  );
  if (reply["ok"] !== true) {
    throw invalid();
  }
  return { private: record(reply["private"] ?? {}), local: reply["local"] };
}

/**
 * Tells the engine, whose bot waits for it, whether this page did what a
 * `local` request asked. Sent once: the engine stops waiting by itself.
 */
async function completeManage(
  key: string,
  approvalId: bigint,
  applied: boolean,
): Promise<void> {
  await request("POST", ROUTE, key, {
    approval_id: approvalId,
    action: "complete",
    applied,
  });
}

/** A checked JSON value with ordinary numbers, for this app's own actions. */
function plain(value: Json): unknown {
  if (typeof value === "bigint") {
    return Number(value);
  }
  if (Array.isArray(value)) {
    return value.map(plain);
  }
  return typeof value === "object" && value !== null
    ? Object.fromEntries(
        Object.entries(value).map(([name, item]) => [name, plain(item)]),
      )
    : value;
}

/** A step that waits for the user, with nothing to show for it yet. */
function waitingFor(kind: Follow["kind"], nodes: readonly number[]): Follow {
  return {
    kind,
    state: "waiting",
    url: null,
    code: null,
    token: null,
    pageCode: false,
    problem: null,
    nodes,
  };
}

/** What the answer to `asked` leaves to do here; refuses one it cannot. */
function followOf(
  asked: ManageRequest,
  secret: Answer["private"],
  nodes: readonly number[],
): Follow | null {
  switch (`${asked.op} ${bodyKind(asked)}`) {
    case "login start":
      // Asked for anew at once: the page may not be known yet.
      return waitingFor("login", nodes);
    case "login poll":
      return Object.keys(secret).length === 0
        ? null
        : waitingFor("login", nodes);
    case "change_mcp_oauth start":
      return { ...waitingFor("mcp", nodes), url: webUrl(secret["url"]).href };
    case "change_integrations start":
      return {
        ...waitingFor("app", nodes),
        url: signInPage(secret["url"]).href,
      };
    case "pair_node ": {
      const token = text(secret["token"]);
      if (!/^[0-9a-f]{64}$/u.test(token)) {
        throw invalid();
      }
      return { ...waitingFor("node", nodes), token };
    }
    default:
      return null;
  }
}

/** Whether the engine itself answered `error`, not the way to it. */
function answered(error: unknown): error is RequestError {
  return error instanceof RequestError && error.status > 0;
}

/**
 * A forbidden MCP OAuth start can mean the engine has no callback URL, or
 * that its endpoint policy refused the server/provider URL. Only the live
 * request's exact start operation has enough context for this diagnosis.
 */
async function mcpStartProblem(
  key: string,
  request: ManageRequest,
): Promise<string> {
  const native = nativeMcp();
  if (isTauri() && !native) {
    return "MCP sign-in needs a web browser. Open croffle in a browser to continue.";
  }
  try {
    const state = await getSignIns(key);
    const serverId = text(request.body?.["id"]);
    if (!state.servers.has(serverId)) {
      return manageFault("forbidden");
    }
    if (!state.enabled) {
      return "MCP sign-in is off. Ask the engine operator to configure its OAuth encryption key.";
    }
    // The app window brings its own callback; this one is for browsers.
    if (state.redirectUri === null && !native) {
      return "Open croffle over HTTPS or use localhost on the engine computer, then try signing in again.";
    }
    return "The engine blocked a sign-in address. Check the MCP server URL and the allowed OAuth endpoints.";
  } catch (error) {
    return answered(error) && error.code === "unauthorized"
      ? manageFault(error.code)
      : manageFault("forbidden");
  }
}

export class ManageFlow {
  readonly #key: string;
  readonly #approvalId: bigint;
  readonly #op: ManageOp;
  readonly #listeners = new Set<() => void>();
  #approved = false;
  #view: View = {
    step: "loading",
    review: null,
    problem: null,
    note: null,
    follow: null,
  };
  /** Bumped by every new step, so a late answer to an older one is ignored. */
  #turn = 0;
  #poll: number | undefined;
  #expiry: number | undefined;

  constructor(key: string, approvalId: bigint, op: ManageOp) {
    this.#key = key;
    this.#approvalId = approvalId;
    this.#op = op;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly snapshot = (): View => this.#view;

  /** The device was replaced while a review or a private sign-in was open. */
  discard(): void {
    this.#turn += 1;
    window.clearTimeout(this.#poll);
    window.clearTimeout(this.#expiry);
    this.#view = {
      step: "ended",
      review: null,
      problem: null,
      note: null,
      follow: null,
    };
  }

  /** Whether this page sent an approval, whatever came of it. */
  get approved(): boolean {
    return this.#approved;
  }

  /** Reads the request, or checks that one already read still waits. */
  readonly load = (): void => {
    const { step } = this.#view;
    if (step !== "sending" && step !== "ended" && step !== "done") {
      void this.#read(null);
    }
  };

  /**
   * Approves the request as it was read, once; resolves to whether the
   * engine carried it out. `nodes` are the IDs of the nodes there are now.
   */
  async approve(
    values: ManageValues,
    nodes: readonly number[],
  ): Promise<boolean> {
    const { step, review: read } = this.#view;
    if (step !== "ready" || read === null) {
      return false;
    }
    const turn = ++this.#turn;
    this.#show({ step: "sending", problem: null });
    const shown = read.mcpServer;
    if (shown !== null) {
      // The request has only the server's ID, which outlives an edit.
      const now = await reviewedServer(this.#key, read.request.body?.["id"]);
      if (turn !== this.#turn) return false;
      if (now !== null && (now.name !== shown.name || now.url !== shown.url)) {
        this.#show({
          step: "ready",
          review: { ...read, mcpServer: now },
          problem: MOVED,
        });
        return false;
      }
    }
    this.#approved = true;
    let answer: Answer | null = null;
    try {
      if (startsMcp(read.request) && nativeMcp()) {
        // The app approves it and opens the page itself: no link comes here.
        await startNativeMcp({
          id: this.#server(),
          approval_id: String(this.#approvalId),
        });
      } else {
        answer = await approveManage(this.#key, this.#approvalId, values);
      }
    } catch (error) {
      if (turn !== this.#turn) return false;
      if (error instanceof RequestError && error.code === "open_failed") {
        this.#unopened(nodes);
        return true;
      }
      // Only the engine knows whether the request still waits.
      const problem =
        answered(error) && error.code === "forbidden" && startsMcp(read.request)
          ? await mcpStartProblem(this.#key, read.request)
          : !answered(error)
            ? UNANSWERED
            : error.code === "invalid" && read.fields.length > 0
              ? "The engine or the provider refused this. Check what you entered."
              : manageFault(error.code);
      if (turn === this.#turn) await this.#read(problem);
      return false;
    }
    if (turn !== this.#turn) return false;
    if (this.#op === "local") {
      await this.#apply(answer?.local ?? null);
      return true;
    }
    try {
      const follow =
        answer === null
          ? waitingFor("mcp", nodes)
          : followOf(read.request, answer.private, nodes);
      this.#show({ step: "done", follow });
      if (follow !== null) {
        this.#expiry = window.setTimeout(
          () => {
            this.#end("expired");
          },
          follow.kind === "node" ? INVITE_LIFETIME_MS : SIGN_IN_MS,
        );
        if (follow.kind === "login" || follow.kind === "mcp") {
          void this.#check(this.#turn);
        }
      }
    } catch {
      this.#show({ step: "done", note: UNUSABLE });
    }
    return true;
  }

  /**
   * The request ran, but no browser opened for its sign-in: it cannot be
   * approved again, so this ends the sign-in and tells how to start another.
   */
  #unopened(nodes: readonly number[]): void {
    this.#show({ step: "done", follow: waitingFor("mcp", nodes) });
    this.#end("failed", UNOPENED);
    cancelSignIn(this.#key, this.#server()).catch(() => {
      // It also ends by itself, or when another one starts.
    });
  }

  /** Does an approved `local` request in this page, once, and tells so. */
  async #apply(body: Json): Promise<void> {
    let problem: string | null = null;
    try {
      await applyLocal(plain(body));
    } catch (error) {
      problem =
        error instanceof Error ? error.message : "This page could not do that.";
    }
    this.#show({ step: "done", problem });
    try {
      await completeManage(this.#key, this.#approvalId, problem === null);
    } catch {
      // What this page did stands, and is never done twice to tell it.
      this.#show({
        note:
          problem === null
            ? "Done here, but the bot could not be told about it."
            : null,
      });
    }
  }

  /** Sends the code a Claude sign-in page shows, once. */
  async submit(entered: string): Promise<void> {
    const { follow } = this.#view;
    if (follow?.kind !== "login" || follow.state !== "waiting") {
      return;
    }
    this.#turn += 1;
    const turn = this.#turn;
    window.clearTimeout(this.#poll);
    this.#follow({ state: "verifying", problem: null });
    try {
      const login = await submitCode(this.#key, this.#account(), entered);
      if (turn === this.#turn) {
        this.#signedIn(login);
      }
    } catch (error) {
      if (turn !== this.#turn) {
        return;
      }
      if (answered(error) && error.code === "invalid") {
        // Refused before it was used: the sign-in still waits.
        this.#follow({
          state: "waiting",
          problem: "The code was refused. Copy it again from the page.",
        });
        this.#again(turn);
      } else {
        this.#end(
          "failed",
          "The sign-in ended. Ask the bot to start it again.",
        );
      }
    }
  }

  /** Ends what waits for the user; a sign-in also ends on the engine. */
  async stop(): Promise<void> {
    const { follow } = this.#view;
    if (follow?.state !== "waiting") {
      return;
    }
    this.#end("stopped");
    const turn = this.#turn;
    try {
      if (follow.kind === "login") {
        const { phase } = await signIn(this.#key, this.#account(), "cancel");
        if (phase === "done" && turn === this.#turn) {
          // It finished first.
          this.#end("done");
        }
      } else if (follow.kind === "mcp") {
        await cancelSignIn(this.#key, this.#server());
      }
    } catch {
      if (turn === this.#turn) {
        this.#follow({
          problem:
            "The engine did not confirm it. The sign-in ends by itself within 10 minutes.",
        });
      }
    }
  }

  /** A new node used the token. */
  readonly paired = (): void => {
    if (this.#view.follow?.state === "waiting") {
      this.#end("done");
    }
  };

  /** Reads the request again; `problem` tells why an approval did not work. */
  async #read(problem: string | null): Promise<void> {
    this.#turn += 1;
    const turn = this.#turn;
    this.#show({ step: "loading", problem });
    let next: Partial<View>;
    try {
      const read = await reviewManage(this.#key, this.#approvalId, this.#op);
      next = {
        step: "ready",
        review: startsMcp(read.request)
          ? {
              ...read,
              // Read again each time: the server may have been edited since.
              mcpServer: await reviewedServer(
                this.#key,
                read.request.body?.["id"],
              ),
            }
          : read,
      };
    } catch (error) {
      next =
        answered(error) &&
        (error.code === "conflict" || error.code === "invalid")
          ? { step: "ended", problem: problem ?? ENDED }
          : { step: "failed", problem: problem ?? UNREAD };
    }
    if (turn === this.#turn) {
      this.#show(next);
    }
  }

  /** The AI account a sign-in is for. */
  #account(): number {
    return id(this.#view.review?.request.body?.["account_id"]);
  }

  /** The MCP server a sign-in is for. */
  #server(): string {
    return text(this.#view.review?.request.body?.["id"]);
  }

  /** Asks how the sign-in goes; one unanswered question is asked again. */
  async #check(turn: number): Promise<void> {
    try {
      if (this.#view.follow?.kind === "login") {
        let login: Login;
        try {
          login = await signIn(this.#key, this.#account(), "poll");
        } catch (error) {
          if (!answered(error) || error.code !== "conflict") {
            throw error;
          }
          // None runs any more: the account tells how it ended.
          login = await signIn(this.#key, this.#account(), "check");
        }
        if (turn === this.#turn) {
          this.#signedIn(login);
        }
        return;
      }
      const server = (await getSignIns(this.#key)).servers.get(this.#server());
      if (turn !== this.#turn) {
        return;
      }
      if (server?.pending === true) {
        this.#again(turn);
      } else if (server?.outcome === "connected") {
        this.#end("done");
      } else {
        this.#end(
          "failed",
          "The sign-in did not finish. Ask the bot to start it again.",
        );
      }
    } catch (error) {
      if (turn !== this.#turn) {
        return;
      }
      if (error instanceof RequestError) {
        this.#end(
          "failed",
          "The sign-in ended. Ask the bot to start it again.",
        );
      } else {
        this.#again(turn);
      }
    }
  }

  #again(turn: number): void {
    window.clearTimeout(this.#poll);
    this.#poll = window.setTimeout(() => {
      void this.#check(turn);
    }, POLL_MS);
  }

  #signedIn({ phase, url, code }: Login): void {
    if (phase !== "waiting") {
      this.#end(
        phase,
        phase === "failed" ? "The sign-in did not finish." : null,
      );
      return;
    }
    const claude = url !== null && official("claude", url);
    if (url !== null && !claude && !official("codex", url)) {
      this.#end("failed", "The sign-in page is not the provider's own.");
      return;
    }
    // A page code that was sent stays verifying until the sign-in ends.
    if (this.#view.follow?.state === "waiting") {
      this.#follow({ url, code, pageCode: claude });
    }
    this.#again(this.#turn);
  }

  /** Nothing waits for the user any more: drops the link, code, and token. */
  #end(
    state: "done" | "failed" | "stopped" | "expired",
    problem: string | null = null,
  ): void {
    this.#turn += 1;
    window.clearTimeout(this.#poll);
    window.clearTimeout(this.#expiry);
    this.#follow({ state, url: null, code: null, token: null, problem });
  }

  #follow(change: Partial<Follow>): void {
    const { follow } = this.#view;
    if (follow !== null) {
      this.#show({ follow: { ...follow, ...change } });
    }
  }

  #show(change: Partial<View>): void {
    this.#view = { ...this.#view, ...change };
    for (const listener of this.#listeners) {
      listener();
    }
  }
}

let flowsKey = "";
const flows = new Map<bigint, ManageFlow>();

/** Drop private links and pending actions from the previous pairing. */
export function forgetManageFlows(current: string): void {
  if (flowsKey === current) return;
  for (const flow of flows.values()) flow.discard();
  flows.clear();
  flowsKey = "";
}

/**
 * The flow of an approval that this page sent itself, or null: only here is
 * its link, or why it failed.
 */
export function approvedFlow(
  key: string,
  approvalId: bigint,
): ManageFlow | null {
  const flow = key === flowsKey ? flows.get(approvalId) : undefined;
  return flow?.approved === true ? flow : null;
}

/**
 * The flow of one approval on this device, kept while the page is open so
 * that leaving the chat loses no link; another pairing starts anew.
 */
export function manageFlow(
  key: string,
  approvalId: bigint,
  op: ManageOp,
): ManageFlow {
  forgetManageFlows(key);
  flowsKey = key;
  let flow = flows.get(approvalId);
  if (flow === undefined) {
    flow = new ManageFlow(key, approvalId, op);
    flows.set(approvalId, flow);
  }
  return flow;
}
