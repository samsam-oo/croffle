import { useEffect, useState, useSyncExternalStore } from "react";

import {
  takeNativeNotification,
  type NativeNotificationPlatform,
  type NativeResponse,
} from "../../nativeNotifications";
import {
  CHANNEL_APPROVALS,
  notificationTarget,
  type NotificationTarget,
} from "../../liveNotifications";
import type { Engine } from "../connection";
import { navigate, openChannelApprovals } from "../shell/navigation";
import { notificationBinding } from "./api";
import type { NotificationPlatform } from "./notificationPlatform";
import {
  NotificationProblem,
  sendNotificationResponse,
} from "./notificationReply";

const OPEN = "croffle-notification-open";

type ReplyEngine = Pick<Engine, "key" | "send" | "status">;

const NO_ENGINE: ReplyEngine = {
  key: "",
  status: "offline",
  send: () => false,
};

/** A reply or answer from a system notification that was not sent. */
export interface NotificationFailure {
  readonly kind: NativeResponse["type"];
  readonly problem: NotificationProblem;
}

interface Failed extends NotificationFailure {
  readonly target: NotificationTarget;
}

export function openNotificationTarget(target: NotificationTarget): void {
  if (target.session_id === CHANNEL_APPROVALS) {
    openChannelApprovals();
    return;
  }
  if (target.session_id === "inbox") {
    navigate("settings", null, "replace");
    navigate("chat", "inbox");
    return;
  }
  navigate("chat", target.session_id);
  navigate("settings", null);
}

function fromLink(link: string | null): NotificationTarget | null {
  if (link === null) return null;
  const [binding, session_id, extra] = link.split(":", 3);
  return extra === undefined
    ? notificationTarget({ binding, session_id })
    : null;
}

/**
 * What the user did in system notifications, until it is carried out here.
 * Only the native command supplies replies, each once; they stay in memory,
 * wait for the connection, go out in order and are never tried twice.
 */
class NotificationActions {
  #engine = NO_ENGINE;
  /** The latest click not yet checked against the pairing. */
  #tap: NotificationTarget | null;
  /** The newest check; the end of an older one is dropped. */
  #check = 0;
  readonly #replies: {
    readonly target: NotificationTarget;
    readonly response: NativeResponse;
  }[] = [];
  #sending = false;
  #taking = false;
  #wakes = 0;
  #failures: readonly Failed[] = [];
  readonly #listeners = new Set<() => void>();

  constructor(tap: NotificationTarget | null) {
    this.#tap = tap;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** The oldest failure not dismissed yet. */
  readonly failure = (): NotificationFailure | null =>
    this.#failures[0] ?? null;

  readonly dismiss = (): void => {
    this.#show(this.#failures.slice(1));
  };

  readonly openFailed = (): void => {
    const failed = this.#failures[0];
    if (failed === undefined) return;
    this.dismiss();
    this.open(failed.target);
  };

  readonly release = (): void => {
    this.follow(NO_ENGINE);
  };

  /** Takes every new state of the engine; acts when it becomes usable. */
  follow(engine: ReplyEngine): void {
    const { key, status } = this.#engine;
    this.#engine = engine;
    if (key === engine.key && status === engine.status) return;
    void this.#route();
    void this.#send();
  }

  open(target: NotificationTarget): void {
    this.#tap = target;
    void this.#route();
  }

  /** Empties the app's queue; a call while it does so makes it look again. */
  async take(platform: NativeNotificationPlatform): Promise<void> {
    this.#wakes += 1;
    if (this.#taking) return;
    this.#taking = true;
    let wake: number;
    do {
      wake = this.#wakes;
      while (this.#ready()) {
        const taken = await takeNativeNotification(platform);
        if (taken === null) break;
        const { target, response } = taken;
        if (response === undefined) {
          this.open(target);
        } else if (response === null) {
          this.#fail({
            target,
            kind: "reply",
            problem: new NotificationProblem(
              "notifications.problem.unreadable",
            ),
          });
        } else {
          // Kept even if the connection was lost while it was taken.
          this.#replies.push({ target, response });
          void this.#send();
        }
      }
    } while (wake !== this.#wakes);
    this.#taking = false;
  }

  #ready(): boolean {
    return this.#engine.key !== "" && this.#engine.status === "online";
  }

  /** A notification can outlive its pairing: never open an unverified one. */
  async #route(): Promise<void> {
    const check = ++this.#check;
    const target = this.#tap;
    if (target === null || !this.#ready()) return;
    const binding = await notificationBinding(this.#engine.key).catch(
      () => null,
    );
    if (check !== this.#check) return;
    this.#tap = null;
    if (target.binding === binding) openNotificationTarget(target);
  }

  /** One at a time, so that replies to one chat keep their order. */
  async #send(): Promise<void> {
    if (this.#sending) return;
    this.#sending = true;
    while (this.#ready()) {
      const reply = this.#replies.shift();
      if (reply === undefined) break;
      const { target, response } = reply;
      const engine = this.#engine;
      try {
        await sendNotificationResponse(
          engine,
          target,
          response,
          () => this.#engine.key === engine.key,
        );
      } catch (error) {
        this.#fail({
          target,
          kind: response.type,
          problem:
            error instanceof NotificationProblem
              ? error
              : new NotificationProblem("notifications.problem.openChat"),
        });
      }
    }
    this.#sending = false;
  }

  #fail(failure: Failed): void {
    this.#show([...this.#failures, failure]);
  }

  #show(failures: readonly Failed[]): void {
    this.#failures = failures;
    for (const listener of this.#listeners) listener();
  }
}

export interface NotificationOpen {
  readonly failure: NotificationFailure | null;
  readonly dismiss: () => void;
  /** Opens the failed reply's chat, if it belongs to this pairing. */
  readonly openFailed: () => void;
}

/**
 * Opens what a clicked notification is about and sends what the user wrote or
 * chose in one, also after a cold start with no chat list loaded yet.
 */
export function useNotificationOpen(
  engine: ReplyEngine,
  platform: NotificationPlatform,
  link: string | null,
): NotificationOpen {
  const [actions] = useState(
    () => new NotificationActions(platform === "web" ? fromLink(link) : null),
  );
  const failure = useSyncExternalStore(actions.subscribe, actions.failure);
  const { key } = engine;
  const online = engine.status === "online";

  useEffect(() => {
    actions.follow(engine);
  }, [actions, engine]);
  useEffect(() => actions.release, [actions]);

  useEffect(() => {
    if (platform !== "web" || typeof navigator.serviceWorker === "undefined")
      return;
    const worker = navigator.serviceWorker;
    // Any script here can post one, so it only names an in-app destination.
    const message = ({ data }: MessageEvent<unknown>) => {
      if (
        typeof data !== "object" ||
        data === null ||
        !("type" in data) ||
        data.type !== OPEN
      ) {
        return;
      }
      const target = notificationTarget(data);
      if (target !== null) actions.open(target);
    };
    worker.addEventListener("message", message);
    return () => {
      worker.removeEventListener("message", message);
    };
  }, [actions, platform]);

  useEffect(() => {
    if (
      !online ||
      key === "" ||
      (platform !== "ios" &&
        platform !== "android" &&
        platform !== "mac" &&
        platform !== "windows")
    ) {
      return;
    }
    let current = true;
    const take = () => {
      if (current) void actions.take(platform);
    };
    const visible = () => {
      if (document.visibilityState === "visible") take();
    };
    // Let the shell receive server_ready first. Do not consume a click in
    // StrictMode's discarded effect.
    queueMicrotask(take);
    window.addEventListener(OPEN, take);
    window.addEventListener("focus", take);
    document.addEventListener("visibilitychange", visible);
    return () => {
      current = false;
      window.removeEventListener(OPEN, take);
      window.removeEventListener("focus", take);
      document.removeEventListener("visibilitychange", visible);
    };
  }, [actions, key, online, platform]);

  return { failure, dismiss: actions.dismiss, openFailed: actions.openFailed };
}
