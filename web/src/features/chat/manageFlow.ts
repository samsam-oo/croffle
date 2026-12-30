/**
 * One of the AI's `/manage` requests on the device that reviews it: reads the
 * exact request, sends the approval with what only the user may enter, and
 * follows what only this device gets back (a sign-in link, a code, or a
 * pairing token). All of it stays in page memory: a link, code, or token goes
 * as soon as it is used, stopped, or expired, and what the user entered is
 * never kept at all.
 */
import { isTauri } from "@tauri-apps/api/core";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { t, type PlainKey } from "../../i18n";
import { POLL_MS } from "../ai/login";
import { official, signIn, submitCode, type Login } from "../ai/api";
import { watch } from "../connection/changes";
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
import { KINDS, type Provider } from "../settings/channels";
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
  /**
   * Why it did not run, or why this page could not do its part. Like the
   * other texts here, in the language at the moment it is read.
   */
  readonly problem: string | null;
  /** What went wrong only after it was done. */
  readonly note: string | null;
  readonly follow: Follow | null;
}

/** Why something went wrong: the text's key, the engine's fault, or an error. */
type Cause = PlainKey | { readonly fault: string } | Error;

/** What is kept of a `View`: causes, as the language may still change. */
interface State extends Omit<View, "problem" | "note" | "follow"> {
  readonly problem: Cause | null;
  readonly note: PlainKey | null;
  readonly follow: FollowState | null;
}

interface FollowState extends Omit<Follow, "problem"> {
  readonly problem: PlainKey | null;
}

function causeText(cause: Cause | null): string | null {
  if (cause === null) return null;
  if (typeof cause === "string") return t(cause);
  return cause instanceof Error ? cause.message : manageFault(cause.fault);
}

/** `state` as it is shown; its texts are made each time they are read. */
function viewOf(state: State): View {
  const { problem, note, follow } = state;
  return {
    ...state,
    get problem() {
      return causeText(problem);
    },
    get note() {
      return causeText(note);
    },
    follow:
      follow === null
        ? null
        : {
            ...follow,
            get problem() {
              return causeText(follow.problem);
            },
          },
  };
}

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
    provider = KINDS.find((known) => known === named) ?? null;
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
      RpcMethod.MANAGE,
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
    await request(RpcMethod.MANAGE, key, {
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
  await request(RpcMethod.MANAGE, key, {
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
function waitingFor(
  kind: Follow["kind"],
  nodes: readonly number[],
): FollowState {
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
): FollowState | null {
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
): Promise<Cause> {
  const native = nativeMcp();
  if (isTauri() && !native) {
    return "chatManage.mcp.needsBrowser";
  }
  try {
    const state = await getSignIns(key);
    const serverId = text(request.body?.["id"]);
    if (!state.servers.has(serverId)) {
      return { fault: "forbidden" };
    }
    if (!state.enabled) {
      return "chatManage.mcp.off";
    }
    // The app window brings its own callback; this one is for browsers.
    if (state.redirectUri === null && !native) {
      return "chatManage.mcp.needsHttps";
    }
    return "chatManage.mcp.blocked";
  } catch (error) {
    return {
      fault:
        answered(error) && error.code === "unauthorized"
          ? error.code
          : "forbidden",
    };
  }
}

export class ManageFlow {
  readonly #key: string;
  readonly #approvalId: bigint;
  readonly #op: ManageOp;
  readonly #listeners = new Set<() => void>();
  #approved = false;
  #state: State = {
    step: "loading",
    review: null,
    problem: null,
    note: null,
    follow: null,
  };
  #view = viewOf(this.#state);
  /** Bumped by every new step, so a late answer to an older one is ignored. */
  #turn = 0;
  #poll: number | undefined;
  #unwatch: (() => void) | undefined;
  #checking = false;
  #checkAgain = false;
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
    this.#unwatch?.();
    this.#unwatch = undefined;
    this.#state = {
      step: "ended",
      review: null,
      problem: null,
      note: null,
      follow: null,
    };
    this.#view = viewOf(this.#state);
  }

  /** Whether this page sent an approval, whatever came of it. */
  get approved(): boolean {
    return this.#approved;
  }

  /** Reads the request, or checks that one already read still waits. */
  readonly load = (): void => {
    const { step } = this.#state;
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
    const { step, review: read } = this.#state;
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
          problem: "chatManage.problem.serverChanged",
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
      const problem: Cause =
        answered(error) && error.code === "forbidden" && startsMcp(read.request)
          ? await mcpStartProblem(this.#key, read.request)
          : !answered(error)
            ? "chatManage.problem.unanswered"
            : error.code === "invalid" && read.fields.length > 0
              ? "chatManage.problem.refused"
              : { fault: error.code };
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
          const turn = this.#turn;
          if (follow.kind === "mcp") {
            this.#unwatch = watch(this.#key, [RpcMethod.MCP_OAUTH_GET], () => {
              void this.#check(turn);
            });
          }
          void this.#check(turn);
        }
      }
    } catch {
      this.#show({ step: "done", note: "chatManage.note.unusable" });
    }
    return true;
  }

  /**
   * The request ran, but no browser opened for its sign-in: it cannot be
   * approved again, so this ends the sign-in and tells how to start another.
   */
  #unopened(nodes: readonly number[]): void {
    this.#show({ step: "done", follow: waitingFor("mcp", nodes) });
    this.#end("failed", "chatManage.follow.unopened");
    cancelSignIn(this.#key, this.#server()).catch(() => {
      // It also ends by itself, or when another one starts.
    });
  }

  /** Does an approved `local` request in this page, once, and tells so. */
  async #apply(body: Json): Promise<void> {
    let problem: Cause | null = null;
    try {
      await applyLocal(plain(body));
    } catch (error) {
      problem = error instanceof Error ? error : "chatManage.local.failed";
    }
    this.#show({ step: "done", problem });
    try {
      await completeManage(this.#key, this.#approvalId, problem === null);
    } catch {
      // What this page did stands, and is never done twice to tell it.
      this.#show({
        note: problem === null ? "chatManage.note.untold" : null,
      });
    }
  }

  /** Sends the code a Claude sign-in page shows, once. */
  async submit(entered: string): Promise<void> {
    const { follow } = this.#state;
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
          problem: "chatManage.follow.codeRefused",
        });
        this.#again(turn);
      } else {
        this.#end("failed", "chatManage.follow.ended");
      }
    }
  }

  /** Ends what waits for the user; a sign-in also ends on the engine. */
  async stop(): Promise<void> {
    const { follow } = this.#state;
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
        this.#follow({ problem: "chatManage.follow.unconfirmed" });
      }
    }
  }

  /** A new node used the token. */
  readonly paired = (): void => {
    if (this.#state.follow?.state === "waiting") {
      this.#end("done");
    }
  };

  /** Reads the request again; `problem` tells why an approval did not work. */
  async #read(problem: Cause | null): Promise<void> {
    this.#turn += 1;
    const turn = this.#turn;
    this.#show({ step: "loading", problem });
    let next: Partial<State>;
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
          ? { step: "ended", problem: problem ?? "chatManage.problem.ended" }
          : { step: "failed", problem: problem ?? "chatManage.problem.unread" };
    }
    if (turn === this.#turn) {
      this.#show(next);
    }
  }

  /** The AI account a sign-in is for. */
  #account(): number {
    return id(this.#state.review?.request.body?.["account_id"]);
  }

  /** The MCP server a sign-in is for. */
  #server(): string {
    return text(this.#state.review?.request.body?.["id"]);
  }

  /** Asks how the sign-in goes; one unanswered question is asked again. */
  async #check(turn: number): Promise<void> {
    if (turn !== this.#turn) return;
    if (this.#checking) {
      this.#checkAgain = true;
      return;
    }
    this.#checking = true;
    try {
      if (this.#state.follow?.kind === "login") {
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
        return;
      } else if (server?.outcome === "connected") {
        this.#end("done");
      } else {
        this.#end("failed", "chatManage.follow.unfinishedAgain");
      }
    } catch (error) {
      if (turn !== this.#turn) {
        return;
      }
      if (error instanceof RequestError) {
        this.#end("failed", "chatManage.follow.ended");
      } else if (this.#state.follow?.kind === "login") {
        this.#again(turn);
      }
    } finally {
      this.#checking = false;
      const again = this.#checkAgain;
      this.#checkAgain = false;
      if (again && turn === this.#turn) void this.#check(turn);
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
        phase === "failed" ? "chatManage.follow.unfinished" : null,
      );
      return;
    }
    const claude = url !== null && official("claude", url);
    if (url !== null && !claude && !official("codex", url)) {
      this.#end("failed", "chatManage.follow.wrongPage");
      return;
    }
    // A page code that was sent stays verifying until the sign-in ends.
    if (this.#state.follow?.state === "waiting") {
      this.#follow({ url, code, pageCode: claude });
    }
    this.#again(this.#turn);
  }

  /** Nothing waits for the user any more: drops the link, code, and token. */
  #end(
    state: "done" | "failed" | "stopped" | "expired",
    problem: PlainKey | null = null,
  ): void {
    this.#turn += 1;
    window.clearTimeout(this.#poll);
    window.clearTimeout(this.#expiry);
    this.#unwatch?.();
    this.#unwatch = undefined;
    this.#follow({ state, url: null, code: null, token: null, problem });
  }

  #follow(change: Partial<FollowState>): void {
    const { follow } = this.#state;
    if (follow !== null) {
      this.#show({ follow: { ...follow, ...change } });
    }
  }

  #show(change: Partial<State>): void {
    this.#state = { ...this.#state, ...change };
    this.#view = viewOf(this.#state);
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
