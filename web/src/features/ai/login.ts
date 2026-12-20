/**
 * The lifecycle of one sign-in as the app drives it, shared by every place
 * that signs in an account: create the account if needed, start the CLI
 * sign-in, poll it, send a Claude page code, cancel, retry, and clean up an
 * abandoned new account. The sign-in link and device code live only in the
 * current view and are dropped as soon as the sign-in stops waiting.
 */
import * as api from "./api";
import { errorCode } from "./names";

/** How often a waiting sign-in asks the engine whether it finished. */
export const POLL_MS = 2000;
/** A code from a sign-in page: no spaces, bounded. */
const PAGE_CODE = /^\S{1,512}$/u;

export type Step =
  | "create"
  | "rename"
  | "start"
  | "poll"
  | "submit"
  | "cancel"
  | "check"
  | "remove";

const UNAVAILABLE: Readonly<Record<Step, string>> = {
  create: "The engine is unavailable right now. Try again.",
  rename: "The engine is unavailable right now. Try again.",
  start: "The sign-in tool is not available on this engine right now.",
  poll: "The engine is unavailable right now. Start the sign-in again.",
  submit: "The engine is unavailable right now. Start the sign-in again.",
  cancel: "The engine is unavailable right now. The sign-in ends by itself.",
  check: "Could not check the account right now. Try again.",
  remove:
    "Could not delete the sign-in files, so the account was kept. Try again.",
};

/** A readable explanation of a failed request in `step`. */
export function message(step: Step, error: unknown): string {
  switch (errorCode(error)) {
    case "invalid":
      if (step === "create" || step === "rename") {
        return "Use 1 to 48 letters, digits, spaces, dots, - and _.";
      }
      return step === "submit"
        ? "The code was refused. Copy it again from the sign-in page."
        : "The engine refused this. Reopen Settings and try again.";
    case "conflict":
      if (step === "remove") {
        return "This account is in use. Try again once its replies and sign-in have ended.";
      }
      return step === "start"
        ? "This account is busy with a reply, a check, or another sign-in. Try again shortly."
        : "This sign-in has ended. Start it again.";
    case "not_found":
      return "This account no longer exists.";
    case "forbidden":
      return "Only the device that started this sign-in can continue it.";
    case "limited":
      return "Too many attempts. Wait a moment and try again.";
    default:
      return UNAVAILABLE[step];
  }
}

export const FAILED = "Sign-in failed. Try again.";

/** What the sign-in shows right now. */
export type View =
  | { readonly step: "creating" }
  | { readonly step: "starting" }
  | {
      readonly step: "waiting";
      /** Official page to open; null until the CLI printed it. */
      readonly url: string | null;
      /** Codex device code to enter on that page. */
      readonly code: string | null;
      /** A Claude page code is on its way to the engine. */
      readonly sending: boolean;
      readonly problem: string | null;
    }
  | { readonly step: "stopping" }
  | { readonly step: "cancelled" }
  | { readonly step: "failed"; readonly problem: string }
  | { readonly step: "connected" };

export interface LoginTarget {
  engineKey: string;
  provider: api.AccountProvider;
  /** Name of the account to create when `accountId` is null. */
  label: string;
  accountId: number | null;
  /** The bot the user signs in for, if known. */
  botId: number | undefined;
}

export interface LoginEvents {
  /** The account is signed in; called once. */
  onConnected: () => void;
  /** The user is done with the sign-in; called once. */
  onClose: () => void;
  /** Account metadata changed (created, signed in, or removed). */
  onChanged: () => void;
}

const IGNORE: LoginEvents = {
  onConnected: () => undefined,
  onClose: () => undefined,
  onChanged: () => undefined,
};

/**
 * What the app knows about the account's sign-in on the engine:
 * - `none`: no sign-in was started, or the engine refused to start one;
 * - `maybe`: one may run, or may have finished without the app seeing it
 *   (a lost answer, a sleeping page, an expired flow);
 * - `out`: the engine confirmed it ended without signing in.
 */
type Known = "none" | "maybe" | "out";

/** How a request to stop the sign-in ended. */
type Stopped =
  | { readonly result: "ended" }
  | { readonly result: "connected" }
  | { readonly result: "unknown"; readonly problem: string };

/** Added when closing could not confirm that the sign-in ended. */
const KEPT_NEW =
  "The new account was kept in Settings, where you can check or remove it.";
const NOT_REMOVED =
  "Could not delete the new account. It stays in Settings, where you can remove it.";
const CLOSE_AGAIN = "Close again to leave it as it is.";

/**
 * One sign-in. Requests that change the flow (create, start, submit,
 * cancel, check, remove) run one after another, so a cancel always follows
 * a start still on its way. Every answer belongs to a generation; an
 * answer of an older one (a poll that crossed a cancel, a submit, or a
 * retry) is ignored. An account created here is removed only once the
 * engine confirmed it never signed in; when that stays unclear it is kept,
 * and the user is told so before the dialog closes.
 */
export class LoginFlow {
  private view: View;
  private readonly target: LoginTarget;
  private readonly listeners = new Set<() => void>();
  private events: LoginEvents = IGNORE;
  private accountId: number | null;
  /** The account was created here and may be removed when abandoned. */
  private created = false;
  private known: Known = "none";
  private connected = false;
  private closing = false;
  private closed = false;
  /** The user was told that closing leaves something unresolved. */
  private warned = false;
  private begun = false;
  private mounted = false;
  private generation = 0;
  private timer: number | undefined;
  private queue: Promise<void> = Promise.resolve();

  constructor(target: LoginTarget) {
    this.target = target;
    this.accountId = target.accountId;
    this.view = { step: target.accountId === null ? "creating" : "starting" };
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  readonly snapshot = (): View => this.view;

  bind(events: LoginEvents): void {
    this.events = events;
  }

  /** Mounted: the first mount starts the sign-in. */
  attach(): void {
    this.mounted = true;
    if (!this.begun) {
      this.begun = true;
      this.enqueue(() => this.begin());
    }
  }

  /**
   * Unmounted. A remount in the same tick (React's StrictMode) keeps the
   * flow; otherwise it is abandoned like a dismissal, without `onClose`.
   */
  detach(): void {
    this.mounted = false;
    queueMicrotask(() => {
      if (!this.mounted && !this.closed) {
        this.closed = true;
        this.abandon();
      }
    });
  }

  /** Starts again after a cancel or a failure, on the same account. */
  retry(): void {
    if (
      this.closing ||
      (this.view.step !== "cancelled" && this.view.step !== "failed")
    ) {
      return;
    }
    this.warned = false;
    this.enqueue(() => this.begin());
  }

  /** Sends the code a Claude sign-in page shows. */
  submit(entered: string): void {
    const view = this.view;
    if (view.step !== "waiting" || view.sending || this.closing) {
      return;
    }
    const code = entered.trim();
    if (!PAGE_CODE.test(code)) {
      this.show({
        ...view,
        problem: message("submit", new api.RequestError(400, "invalid")),
      });
      return;
    }
    const generation = this.next();
    this.show({ ...view, sending: true, problem: null });
    this.enqueue(async () => {
      const id = this.accountId;
      if (id === null || generation !== this.generation) {
        return;
      }
      try {
        this.settle(
          generation,
          await api.submitCode(this.target.engineKey, id, code),
        );
      } catch (error) {
        if (generation !== this.generation) {
          return;
        }
        if (errorCode(error) === "invalid") {
          // Refused before it reached the CLI: the sign-in still waits.
          this.show({
            ...view,
            sending: false,
            problem: message("submit", error),
          });
          this.schedule(generation);
        } else {
          this.fail(message("submit", error));
        }
      }
    });
  }

  /** Stops the sign-in and stays open, ready to try again. */
  cancel(): void {
    const { step } = this.view;
    if (
      this.closing ||
      (step !== "creating" && step !== "starting" && step !== "waiting")
    ) {
      return;
    }
    this.next();
    this.show({ step: "stopping" });
    this.enqueue(async () => {
      const stopped = await this.stop();
      if (stopped.result === "ended") {
        this.show({ step: "cancelled" });
      } else if (stopped.result === "unknown") {
        this.fail(stopped.problem);
      }
    });
  }

  /**
   * The user closes the sign-in: stop it, remove an account created here
   * that the engine confirmed never signed in, then close. A sign-in that
   * finished meanwhile shows its success instead. What cannot be confirmed
   * is shown once; closing again then leaves it as it is.
   */
  dismiss(): void {
    if (this.closed) {
      return;
    }
    if (this.connected) {
      this.close();
      return;
    }
    if (this.closing) {
      return;
    }
    this.closing = true;
    this.next();
    this.show({ step: "stopping" });
    this.enqueue(async () => {
      const stopped = await this.stop();
      if (stopped.result === "connected") {
        return;
      }
      if (stopped.result === "unknown") {
        this.unresolved(
          [stopped.problem, this.created ? KEPT_NEW : "", CLOSE_AGAIN]
            .filter((part) => part !== "")
            .join(" "),
        );
        return;
      }
      if (!(await this.discard())) {
        this.unresolved(NOT_REMOVED);
        return;
      }
      this.close();
    });
  }

  /** Shows `problem` once and stays open; the next dismissal closes. */
  private unresolved(problem: string): void {
    if (this.warned) {
      this.close();
      return;
    }
    this.warned = true;
    this.closing = false;
    this.fail(problem);
  }

  private abandon(): void {
    this.closing = true;
    this.next();
    this.enqueue(async () => {
      if ((await this.stop()).result === "ended") {
        await this.discard();
      }
    });
  }

  private close(): void {
    this.closed = true;
    this.events.onClose();
  }

  private enqueue(task: () => Promise<void>): void {
    this.queue = this.queue.then(task);
  }

  /** A new generation: older answers and the pending poll are void. */
  private next(): number {
    window.clearTimeout(this.timer);
    this.timer = undefined;
    this.generation += 1;
    return this.generation;
  }

  private show(view: View): void {
    this.view = view;
    for (const listener of this.listeners) {
      listener();
    }
  }

  private fail(problem: string): void {
    this.next();
    this.show({ step: "failed", problem });
  }

  private connect(): void {
    this.next();
    if (this.connected) {
      return;
    }
    this.connected = true;
    this.closing = false;
    this.show({ step: "connected" });
    this.events.onChanged();
    if (!this.closed) {
      this.events.onConnected();
    }
  }

  private async begin(): Promise<void> {
    if (this.closing) {
      return;
    }
    const generation = this.next();
    const { engineKey, provider, label, botId } = this.target;
    let id = this.accountId;
    if (id === null) {
      this.show({ step: "creating" });
      try {
        id = await api.createAccount(engineKey, provider, label);
      } catch (error) {
        if (generation === this.generation) {
          this.fail(message("create", error));
        }
        return;
      }
      this.accountId = id;
      this.created = true;
      this.events.onChanged();
      if (generation !== this.generation) {
        return;
      }
    }
    this.show({ step: "starting" });
    const before = this.known;
    // The engine may start a sign-in even if its answer gets lost.
    this.known = "maybe";
    try {
      this.settle(generation, await api.signIn(engineKey, id, "start", botId));
    } catch (error) {
      // An HTTP answer means the start was refused, so nothing new runs.
      if (error instanceof api.RequestError && error.status > 0) {
        this.known = before;
      }
      if (generation === this.generation) {
        this.fail(message("start", error));
      }
    }
  }

  private settle(generation: number, login: api.Login): void {
    if (login.phase === "failed") {
      this.known = "out";
    }
    if (generation !== this.generation) {
      return;
    }
    switch (login.phase) {
      case "done":
        this.connect();
        return;
      case "failed":
        this.fail(FAILED);
        return;
      case "waiting": {
        const { url, code } = login;
        if (url !== null && !api.official(this.target.provider, url)) {
          this.fail(message("start", new api.RequestError(0, "invalid")));
          return;
        }
        const problem = this.view.step === "waiting" ? this.view.problem : null;
        this.show({ step: "waiting", url, code, sending: false, problem });
        this.schedule(generation);
      }
    }
  }

  private schedule(generation: number): void {
    const id = this.accountId;
    if (id === null) {
      return;
    }
    window.clearTimeout(this.timer);
    this.timer = window.setTimeout(() => {
      api.signIn(this.target.engineKey, id, "poll").then(
        (login) => {
          this.settle(generation, login);
        },
        (error: unknown) => {
          if (generation === this.generation) {
            this.fail(message("poll", error));
          }
        },
      );
    }, POLL_MS);
  }

  /**
   * Ends a sign-in the engine may still run, and finds out whether it
   * signed the account in. A cancel answers that itself; when no sign-in
   * of this device runs any more (it may have finished unseen), the
   * account's status decides.
   */
  private async stop(): Promise<Stopped> {
    const id = this.accountId;
    if (this.connected) {
      return { result: "connected" };
    }
    if (this.known !== "maybe" || id === null) {
      return { result: "ended" };
    }
    const { engineKey } = this.target;
    let login: api.Login;
    try {
      login = await api.signIn(engineKey, id, "cancel");
    } catch (error) {
      if (errorCode(error) !== "conflict") {
        return { result: "unknown", problem: message("cancel", error) };
      }
      try {
        login = await api.signIn(engineKey, id, "check");
      } catch (checkError) {
        return { result: "unknown", problem: message("check", checkError) };
      }
    }
    switch (login.phase) {
      case "done":
        this.connect();
        return { result: "connected" };
      case "failed":
        this.known = "out";
        return { result: "ended" };
      case "waiting":
        return {
          result: "unknown",
          problem: message("cancel", new api.RequestError(0, "unavailable")),
        };
    }
  }

  /**
   * Removes an account created here that never signed in. False when the
   * engine kept it.
   */
  private async discard(): Promise<boolean> {
    const id = this.accountId;
    if (!this.created || this.connected || id === null) {
      return true;
    }
    try {
      await api.removeAccount(this.target.engineKey, id);
    } catch {
      return false;
    }
    this.accountId = null;
    this.created = false;
    this.known = "none";
    this.events.onChanged();
    return true;
  }
}
