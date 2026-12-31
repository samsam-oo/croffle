import { useEffect, useMemo, useState, useSyncExternalStore } from "react";

import {
  nativeNotifications,
  notificationKey,
  notifyDesktop,
  windowsNotifications,
  type NotificationsAnswer,
  type NotificationsFault,
} from "../../nativeNotifications";
import {
  browserPushSupported,
  checkBrowserPush,
  disableBrowserPush,
  enableBrowserPush,
} from "../../browserPush";
import {
  CHANNEL_APPROVALS,
  subscribeInboxNotifications,
  subscribeLiveNotifications,
  type NotificationAlert,
} from "../../liveNotifications";
import { t } from "../../i18n";
import { suppressAlert, watchAlertView, watchInput } from "../inbox/visibility";
import * as api from "./api";
import {
  TAB_NOTIFICATIONS,
  notificationPlatform,
  saveTabNotifications,
  tabNotificationChoice,
  type NotificationPlatform,
} from "./notificationPlatform";

const TOKEN_CHANGED = "croffle-push-token-changed";

/**
 * What did not work, as far as the user can tell: reading the state
 * (`check`), registering this device again (`renew`), turning notifications
 * on or off (`on`, `off`), telling the gateway that they are off (`leave`),
 * or what the app answered.
 */
type NotificationsProblem =
  | "check"
  | "renew"
  | "on"
  | "off"
  | "leave"
  | "delivery"
  | Exclude<NotificationsFault, "unavailable">;

/**
 * How the last test went, as far as anyone can tell: never that it was seen.
 * `local` was handed to this device's own notifications or tab, without the
 * engine. `old` is an engine that cannot send one.
 */
export type TestNotification =
  | api.TestPush
  | {
      readonly result:
        | "sending"
        | "local"
        | "denied"
        | "unsupported"
        | "offline"
        | "old"
        | "failed";
    };

interface State {
  /** The engine's notification gateway, null for none; undefined until known. */
  readonly gateway: string | null | undefined;
  /** The desktop app has opted into live alerts without remote delivery. */
  readonly local?: boolean;
  /** Whether this device wants notifications; null until known. */
  readonly on: boolean | null;
  /** The choice being applied, or null. */
  readonly switching: boolean | null;
  readonly problem: NotificationsProblem | null;
  readonly banner: NotificationAlert | null;
  /** Null until the user asks for one. */
  readonly test: TestNotification | null;
}

export interface Notifications extends State {
  readonly platform: NotificationPlatform;
  /** Native app icon: show unread messages, clear them, or no such icon. */
  readonly appBadge?: boolean | undefined;
  readonly online: boolean;
  readonly choose: (on: boolean) => void;
  /** Sends a test the way this device gets its real notifications. */
  readonly sendTest: () => void;
  /** Closes this alert; does nothing once another one took its place. */
  readonly dismiss: (alert: NotificationAlert) => void;
  /** Keeps this alert in place while the user answers in it. */
  readonly hold: (alert: NotificationAlert, held: boolean) => void;
  /** Reads the state again and registers this device again if it has to be. */
  readonly refresh: () => void;
}

const UNKNOWN: State = {
  gateway: undefined,
  on: null,
  switching: null,
  problem: null,
  banner: null,
  test: null,
};

/** The paired device's choice. Credentials stay with the app or browser. */
class DeviceNotifications {
  readonly platform = notificationPlatform();
  #state = UNKNOWN;
  /** A check in progress must not overwrite a newer browser or Windows choice. */
  #choiceRevision = 0;
  #browserReady = false;
  readonly #listeners = new Set<() => void>();
  #key = "";
  #online = false;
  #windowsBinding: string | undefined;
  /** Steps run one at a time, so the engine ends up with the last token. */
  #steps = Promise.resolve();
  /** Which device already has a native registration check queued. */
  #checkWaits = "";
  #revision = 0;
  // Cursors and Inbox occurrence IDs have no common ordering.
  #order = 0;
  #latest = 0;
  /** The banner has a draft in it, so a later alert waits in `#waiting`. */
  #held = false;
  #waiting: { alert: NotificationAlert; chat: string } | null = null;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  getSnapshot(key: string): State {
    return this.#key === key ? this.#state : UNKNOWN;
  }

  /** Follows the paired device; each time it comes online, checks again. */
  follow(key: string, online: boolean): void {
    this.#online = online;
    if (key !== this.#key) {
      this.#key = key;
      this.#windowsBinding = undefined;
      ++this.#revision;
      this.#checkWaits = "";
      this.#browserReady = false;
      this.#set(UNKNOWN);
      if (key === "") return;
      if (this.platform === "tab") {
        this.check();
        return;
      }
      if (
        this.platform === "unsupported" ||
        (this.platform === "web" && !browserPushSupported())
      ) {
        this.#set({ ...UNKNOWN, on: false, problem: "unsupported" });
      }
    }
    if (
      online &&
      (this.platform !== "tab" || tabNotificationChoice() === "legacy")
    ) {
      this.check();
    }
  }

  readonly check = (): void => {
    if (this.#key === "" || this.#state.problem === "unsupported") return;
    if (this.platform === "tab") {
      const choice = tabNotificationChoice();
      this.#set({ ...this.#state, on: choice !== null });
      if (choice === "legacy") {
        const key = this.#key;
        void api.alertPreferences(key, { legacy: true }).then(
          () => {
            if (this.#key === key && tabNotificationChoice() === "legacy") {
              saveTabNotifications(true);
            }
          },
          // Leave the old marker until we can migrate this device.
          () => undefined,
        );
      }
      return;
    }
    if (this.platform === "web") {
      if (this.#state.switching === null) void this.#browser("check");
      return;
    }
    if (this.platform === "windows") {
      if (this.#state.switching === null) void this.#windows(this.#key, "sync");
      return;
    }
    if (this.#checkWaits === this.#key) return;
    this.#checkWaits = this.#key;
    this.#run((key) => {
      this.#checkWaits = "";
      return this.#check(key);
    });
  };

  readonly choose = (on: boolean): void => {
    if (this.#key === "") return;
    if (this.platform === "tab") {
      saveTabNotifications(on);
      this.#set({ ...this.#state, on });
      return;
    }
    this.#set({ ...this.#state, switching: on, problem: null });
    if (this.platform === "web") {
      // Do not enqueue this: browsers require the click's user activation.
      void this.#browser(on ? "on" : "off");
    } else if (this.platform === "windows") {
      // Disabling must not wait for a pending network lookup.
      void this.#windows(this.#key, on ? "enable" : "disable");
    } else if (on) {
      this.#run((key) => this.#turnOn(key));
    } else {
      // At once: it also ends a registration that a step still waits for.
      const app = nativeNotifications("disable", "");
      this.#run((key) => this.#turnOff(key, app));
    }
  };

  readonly sendTest = (): void => {
    if (this.#key === "" || this.#state.test?.result === "sending") return;
    const key = this.#key;
    this.#apply(key, { test: { result: "sending" } });
    void this.#test(key)
      .catch((): TestNotification => ({ result: "failed" }))
      .then((test) => {
        this.#apply(key, { test });
        // The engine dropped the registration: get this device a new one.
        if (test.result === "gone" && key === this.#key) this.check();
      });
  };

  async #test(key: string): Promise<TestNotification> {
    const { platform } = this;
    const { on, problem } = this.#state;
    if (problem === "unsupported" || problem === "mismatch")
      return { result: "unsupported" };
    if (problem === "denied") return { result: "denied" };
    if (!this.#online) return { result: "offline" };
    if (platform === "ios" || platform === "android" || platform === "web") {
      const { test } = await api.getNotifications(key);
      return test
        ? api.testNotification(key, platform === "web")
        : { result: "old" };
    }
    // An open Mac app shows no push, and the others have none. Like real
    // alerts while they run, it goes straight to what they show those with.
    if (on === false) return { result: "not_enabled" };
    if (on === null) return { result: "failed" };
    const alert: NotificationAlert = {
      binding: await api.notificationBinding(key),
      // A fixed destination that every app with notifications opens.
      session_id: "inbox",
      kind: "answer_needed",
      title: "Croffle",
      body: t("notifications.test.body"),
    };
    if (key !== this.#key) return { result: "failed" };
    if (platform === "tab") {
      this.#latest = ++this.#order;
      this.#present(alert, "inbox");
      return { result: "local" };
    }
    const fault = await notifyDesktop(alert);
    if (fault === null) return { result: "local" };
    return { result: fault === "denied" ? "denied" : "failed" };
  }

  /** Shows it in the tab, unless the user is writing in another alert. */
  #present(alert: NotificationAlert, chat: string): void {
    if (this.#held) this.#waiting = { alert, chat };
    else this.#showBanner(alert);
  }

  /** No push token, gateway or legacy all-replies opt-in on Windows. */
  async #windows(
    key: string,
    action: "sync" | "enable" | "disable",
  ): Promise<void> {
    const revision = ++this.#choiceRevision;
    const current = () =>
      key === this.#key && revision === this.#choiceRevision;
    const checking = action === "sync";
    const problem = checking ? "check" : action === "enable" ? "on" : "off";
    let binding: string | undefined;
    if (action !== "disable") {
      try {
        binding = await api.notificationBinding(key);
        if (!current() || !this.#canRegister(key)) return;
        if (action === "enable") {
          await api.alertPreferences(key, { legacy: false });
          if (!current() || !this.#canRegister(key)) return;
        }
      } catch {
        if (current()) this.#apply(key, { problem, switching: null });
        return;
      }
    }
    const answer = await windowsNotifications(action, binding);
    if (!current()) return;
    if (typeof answer !== "boolean") {
      this.#apply(key, {
        on: checking && answer === "denied" ? true : this.#state.on,
        switching: null,
        problem: answer === "unavailable" ? problem : answer,
      });
      return;
    }
    this.#windowsBinding = answer ? binding : undefined;
    this.#apply(key, {
      local: answer,
      on: answer,
      switching: null,
      problem: null,
    });
  }

  #canRegister(key: string): boolean {
    return (
      key === this.#key &&
      this.#state.switching !== false &&
      this.#listeners.size !== 0
    );
  }

  /** The native preview key goes straight to the paired engine, never state. */
  async #hand(
    key: string,
    token: string | null,
    httpPreview?: true,
  ): Promise<boolean> {
    let previewKey: string | null = null;
    if (token !== null) {
      previewKey = await notificationKey(async () => {
        const binding = await api.notificationBinding(key);
        return this.#canRegister(key) ? binding : null;
      }, httpPreview);
      if (!this.#canRegister(key)) return false;
    }
    try {
      await api.setNotifications(
        key,
        token,
        previewKey,
        this.platform === "ios" || this.platform === "android",
      );
      return true;
    } catch {
      return false;
    }
  }

  readonly dismiss = (alert: NotificationAlert): void => {
    if (alert === this.#state.banner) this.#showWaiting();
  };

  readonly hold = (alert: NotificationAlert, held: boolean): void => {
    if (alert !== this.#state.banner) return;
    this.#held = held;
    if (!held && this.#waiting !== null) this.#showWaiting();
  };

  #showWaiting(): void {
    const next = this.#waiting;
    this.#showBanner(
      next !== null && !suppressAlert(this.#key, next.chat) ? next.alert : null,
    );
  }

  #showBanner(banner: NotificationAlert | null): void {
    this.#held = false;
    this.#waiting = null;
    this.#set({ ...this.#state, banner });
  }

  readonly alertLive = (cursor: bigint): void => {
    void this.#deliver(cursor);
  };

  readonly alertInbox = (
    key: string,
    id: string,
    chat: string | null,
  ): void => {
    if (key === this.#key) void this.#deliver(id, chat);
  };

  async #deliver(
    source: bigint | string,
    chat: string | null = null,
  ): Promise<void> {
    if (!this.#state.on || this.#state.switching !== null) return;
    const key = this.#key;
    if (suppressAlert(key, chat)) return;
    const revision = this.#revision;
    const order = ++this.#order;
    // An Inbox item may have no alert. Keep the current one until it does.
    if (typeof source === "bigint") {
      this.#latest = order;
      if (this.#state.banner !== null && !this.#held) this.#showBanner(null);
    }
    // The paired lookup supplies both content and destination. Unlike a push,
    // the banner lives only for this pairing and is cleared on a key change.
    const alert = await api.notificationPreview(key, source).catch(() => null);
    if (
      revision !== this.#revision ||
      this.#listeners.size === 0 ||
      alert === null ||
      (this.platform === "windows" && alert.binding !== this.#windowsBinding) ||
      suppressAlert(key, chat ?? `chat:${alert.session_id}`)
    ) {
      return;
    }
    if (this.platform === "tab") {
      if (order < this.#latest) return;
      this.#latest = order;
      this.#present(alert, chat ?? `chat:${alert.session_id}`);
      return;
    }
    const fault = await notifyDesktop(alert);
    // Older apps reject a non-chat destination like a missing permission.
    // That must not end the alerts they can show.
    if (
      this.platform === "mac" &&
      fault === "denied" &&
      (alert.session_id === CHANNEL_APPROVALS || alert.session_id === "inbox")
    )
      return;
    if (fault !== null && revision === this.#revision) {
      this.#apply(key, {
        problem: fault === "unavailable" ? "delivery" : fault,
      });
    }
  }

  async #browser(action: "check" | "on" | "off"): Promise<void> {
    const key = this.#key;
    const revision = ++this.#choiceRevision;
    try {
      let on = false;
      if (action === "on") on = await enableBrowserPush(key);
      else if (action === "off") await disableBrowserPush(key);
      else on = await checkBrowserPush(key);
      if (key !== this.#key || revision !== this.#choiceRevision) return;
      if (action !== "off") this.#browserReady = true;
      this.#apply(key, {
        on,
        switching: null,
        problem: !this.#browserReady
          ? "check"
          : action === "on" && !on
            ? "on"
            : null,
      });
    } catch (error) {
      if (key !== this.#key || revision !== this.#choiceRevision) return;
      const reason = error instanceof Error ? error.message : "";
      const refused = reason === "denied" || reason === "unsupported";
      if (action === "check") this.#browserReady = reason === "denied";
      this.#apply(key, {
        on: refused || action === "on" ? false : this.#state.on,
        switching: null,
        problem: refused ? reason : action,
      });
    }
  }

  #set(state: State): void {
    if (this.#state.on && (!state.on || state.switching === false)) {
      ++this.#revision;
      this.#state = { ...state, banner: null };
    } else {
      this.#state = state;
    }
    if (this.#state.banner === null) {
      this.#held = false;
      this.#waiting = null;
    }
    for (const listener of this.#listeners) {
      listener();
    }
  }

  /** Applies `patch`, unless the device was unpaired meanwhile. */
  #apply(key: string, patch: Partial<State>): void {
    if (key === this.#key) {
      this.#set({ ...this.#state, ...patch });
    }
  }

  /** Queues `step`, which never rejects. */
  #run(step: (key: string) => Promise<void>): void {
    const key = this.#key;
    this.#steps = this.#steps.then(() => {
      if (key === this.#key) return step(key);
      return undefined;
    });
  }

  async #check(key: string): Promise<void> {
    let known: api.NotificationsState;
    try {
      known = await api.getNotifications(key);
    } catch {
      this.#apply(key, { problem: "check" });
      return;
    }
    if (key !== this.#key) return;
    const { gateway, enabled } = known;
    if (gateway === null && this.platform !== "mac") {
      this.#apply(key, { gateway, on: false, problem: null });
      return;
    }
    // The engine drops a token the gateway no longer takes, so without one
    // there, the one the app still has is of no use either.
    const answer = await nativeNotifications(
      enabled || gateway === null ? "sync" : "renew",
      gateway ?? "",
    );
    if (key !== this.#key) {
      return;
    }
    if ("fault" in answer) {
      const { fault } = answer;
      this.#apply(key, {
        gateway,
        // A denied sync is an existing opt-in with permission withdrawn.
        // Leave the user able to turn it off or restore permission.
        on: fault !== "unsupported",
        problem: fault === "unavailable" ? "renew" : fault,
      });
      return;
    }
    const on = answer.token !== null || answer.local === true;
    if (answer.local) {
      // Local-only opt-ins predate the engine's registration records.
      await api.alertPreferences(key, { legacy: true }).catch(() => null);
      if (key !== this.#key) return;
    }
    // Always hand over an existing token: the app may have replaced it.
    const handed =
      answer.token !== null || enabled
        ? await this.#hand(key, answer.token, answer.httpPreview)
        : true;
    this.#apply(key, {
      gateway,
      local: answer.local === true,
      on,
      problem: on && !handed ? "renew" : null,
    });
  }

  async #turnOn(key: string): Promise<void> {
    const { gateway } = this.#state;
    if (gateway === undefined) {
      this.#apply(key, { switching: null });
      return;
    }
    const answer = await nativeNotifications("enable", gateway ?? "");
    // Unpairing turned them off in the app; the token is for no one else.
    if (!this.#canRegister(key)) {
      return;
    }
    if ("fault" in answer) {
      const { fault } = answer;
      this.#apply(key, {
        on: false,
        switching: null,
        problem: fault === "unavailable" ? "on" : fault,
      });
      return;
    }
    const { token } = answer;
    // Mark a new local opt-in before a subsequent sync can mistake it for
    // an existing all-replies device. Re-enabling never resets saved choices.
    const handed = answer.local
      ? await api.alertPreferences(key, { legacy: false }).then(
          () => true,
          () => false,
        )
      : token !== null && (await this.#hand(key, token, answer.httpPreview));
    if (!handed && key === this.#key) {
      // Shown as off, so it must not come on by itself later.
      await nativeNotifications("disable", "");
    }
    const on = handed;
    this.#apply(key, {
      local: answer.local === true,
      on,
      switching: null,
      problem: on ? null : "on",
    });
  }

  /** Either answer is enough for none to arrive any more. */
  async #turnOff(
    key: string,
    app: Promise<NotificationsAnswer>,
  ): Promise<void> {
    const [answer, forgotten] = await Promise.all([
      app,
      this.#state.gateway === null || this.#hand(key, null),
    ]);
    if ("token" in answer) {
      this.#apply(key, {
        on: false,
        switching: null,
        // Turning them on again needs what no check could read so far.
        problem: this.#state.gateway === undefined ? "check" : null,
      });
    } else if (forgotten || answer.fault === "unavailable") {
      this.#apply(key, { on: false, switching: null, problem: "leave" });
    } else {
      this.#apply(key, { switching: null, problem: "off" });
    }
  }
}

/** Refresh registrations on connection, never requesting permission here. */
export function useNotifications(key: string, online: boolean): Notifications {
  const [device] = useState(() => new DeviceNotifications());
  const state = useSyncExternalStore(device.subscribe, () =>
    device.getSnapshot(key),
  );
  const { platform } = device;

  useEffect(() => {
    device.follow(key, online);
    if (key === "") return;
    if (platform === "tab") {
      const changed = (event: StorageEvent) => {
        if (event.key === TAB_NOTIFICATIONS || event.key === null)
          device.check();
      };
      window.addEventListener("storage", changed);
      return () => {
        window.removeEventListener("storage", changed);
      };
    }
    if (!online) return;
    if (platform === "android") {
      // The event carries no credentials. As on reconnect, only the app can
      // renew an existing registration, without prompting or opting in.
      window.addEventListener(TOKEN_CHANGED, device.check);
      return () => {
        window.removeEventListener(TOKEN_CHANGED, device.check);
      };
    }
    if (platform !== "mac" && platform !== "windows" && platform !== "web")
      return;
    const shown = () => {
      if (document.visibilityState === "visible") device.check();
    };
    document.addEventListener("visibilitychange", shown);
    return () => {
      document.removeEventListener("visibilitychange", shown);
    };
  }, [device, key, online, platform]);

  const enabled =
    key !== "" &&
    state.on === true &&
    state.switching === null &&
    state.problem !== "denied" &&
    state.problem !== "unsupported" &&
    state.problem !== "mismatch";
  useEffect(() => {
    if (enabled && online) return watchAlertView(key);
    return undefined;
  }, [enabled, key, online]);

  // Also without alerts here: what is seen on this device needs none elsewhere.
  useEffect(() => {
    if (key !== "" && online) return watchInput(key, enabled);
    return undefined;
  }, [enabled, key, online]);

  const live =
    enabled &&
    (platform === "mac" || platform === "windows" || platform === "tab");
  useEffect(() => {
    if (live) return subscribeLiveNotifications(device.alertLive);
    return undefined;
  }, [device, live]);

  // A registered Mac gets these by push: unlike cursors they have no socket
  // receipt to prevent duplicates. A local-only Mac uses the feed like HTTP.
  useEffect(() => {
    if (live && (platform === "tab" || state.local)) {
      return subscribeInboxNotifications(device.alertInbox);
    }
    return undefined;
  }, [device, live, platform, state.local]);

  return useMemo(
    () => ({
      ...state,
      platform,
      appBadge:
        platform === "mac" ||
        platform === "windows" ||
        platform === "ios" ||
        platform === "android"
          ? enabled
          : undefined,
      online,
      choose: device.choose,
      sendTest: device.sendTest,
      refresh: device.check,
      dismiss: device.dismiss,
      hold: device.hold,
    }),
    [state, platform, enabled, online, device],
  );
}
