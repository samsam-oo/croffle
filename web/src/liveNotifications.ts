import type { Item } from "./features/inbox/api";

/**
 * In place of a chat: the approvals that linked channels wait for. The
 * engine never names the hidden chat behind one.
 */
export const CHANNEL_APPROVALS = "0";

/**
 * A click names a chat, channel approvals or the Inbox on exactly one
 * pairing, never an arbitrary URL.
 */
export interface NotificationTarget {
  readonly binding: string;
  readonly session_id: string;
}

/** An open question simple enough to answer in the notification itself. */
export interface NotificationQuestion {
  readonly request_id: string;
  readonly mode: "text" | "boolean" | "choice";
}

export interface NotificationAlert extends NotificationTarget {
  readonly kind: "reply_finished" | "answer_needed";
  readonly title: string;
  readonly body: string;
  /** Only on a finished reply to a schedule or a check-back. */
  readonly scheduled?: true;
  /** Only on `answer_needed`; without it, the question needs its chat. */
  readonly question?: NotificationQuestion;
  /**
   * Only on `answer_needed` without a question: a request to approve or deny
   * in the app, never in the notification.
   */
  readonly approval?: true;
}

export function isRequestId(value: unknown): value is string {
  return typeof value === "string" && /^[0-9a-f]{32}$/.test(value);
}

export function isBinding(value: unknown): value is string {
  return typeof value === "string" && /^[a-f0-9]{32}$/.test(value);
}

export function notificationTarget(value: unknown): NotificationTarget | null {
  if (
    typeof value !== "object" ||
    value === null ||
    !("binding" in value) ||
    !isBinding(value.binding) ||
    !("session_id" in value) ||
    typeof value.session_id !== "string" ||
    (value.session_id !== "inbox" &&
      (!/^(?:0|[1-9]\d{0,18})$/.test(value.session_id) ||
        BigInt(value.session_id) > 2n ** 63n - 1n))
  ) {
    return null;
  }
  return { binding: value.binding, session_id: value.session_id };
}

/**
 * An event to ask the engine for an alert about. `uncertain` is set where
 * the event may as well tell that nothing is left to do.
 */
export type LiveEvent = readonly [cursor: bigint, uncertain?: true];
type Listener = (...event: LiveEvent) => void;
const listeners = new Set<Listener>();

/** Listen only while this device uses the open page for notifications. */
export function subscribeLiveNotifications(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Called by the event stream after Ready, never for replay or history. */
export function notifyLive(...event: LiveEvent): void {
  for (const listener of listeners) {
    listener(...event);
  }
}

type InboxListener = (key: string, id: string, chat: string | null) => void;
const inboxListeners = new Set<InboxListener>();

export function subscribeInboxNotifications(
  listener: InboxListener,
): () => void {
  inboxListeners.add(listener);
  return () => {
    inboxListeners.delete(listener);
  };
}

/** Local-only delivery needs the live feed even when the window is hidden. */
export function hasLiveInboxNotifications(): boolean {
  return inboxListeners.size !== 0;
}

/** Only new activity without a live cursor. The feed owns the replay boundary. */
export function notifyInboxItem(key: string, item: Item): void {
  if (inboxListeners.size === 0) return;
  const chat =
    item.room !== null
      ? `room:${item.room}`
      : item.session !== null
        ? `chat:${item.session}`
        : null;
  for (const listener of inboxListeners) listener(key, item.id, chat);
}
