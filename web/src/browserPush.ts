import { onComputer } from "./computer";
import { flag, record, request, text } from "./features/connection/http";
import { RpcMethod } from "./generated/croffle/v1/rpc_pb";
const SCOPE = "/assets/";
const PREFERENCE = "croffle.web-push";
// The check runs before Settings offers to turn push on. A failed capability
// check must not lead to a permission dialog for a service that cannot send.
let engineAvailable = true;

/** Even loopback HTTP uses only notifications inside an open tab. */
export function browserPushSupported(): boolean {
  return (
    location.protocol === "https:" &&
    typeof Notification !== "undefined" &&
    typeof Notification.requestPermission === "function" &&
    typeof PushManager !== "undefined" &&
    typeof navigator.serviceWorker !== "undefined" &&
    typeof crypto.subtle !== "undefined"
  );
}

/** A different pairing at this origin must opt in for itself. */
async function fingerprint(key: string): Promise<string> {
  const bytes = new TextEncoder().encode(`${PREFERENCE}:${key}`);
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return btoa(String.fromCharCode(...new Uint8Array(hash)));
}

function subscriptionBody(subscription: PushSubscription) {
  const keys = subscription.toJSON().keys;
  const auth = keys?.["auth"];
  const p256dh = keys?.["p256dh"];
  if (!auth || !p256dh) throw new Error("unavailable");
  return { endpoint: subscription.endpoint, keys: { p256dh, auth } };
}

async function engine(key: string, subscription?: PushSubscription | null) {
  const body =
    subscription === undefined
      ? undefined
      : {
          subscription:
            subscription === null ? null : subscriptionBody(subscription),
          // Only a phone's alerts wait while a computer is in use.
          ...(subscription !== null && !onComputer()
            ? { push_only: true }
            : {}),
        };
  const reply = record(
    await request(
      body ? RpcMethod.WEB_NOTIFICATIONS_SET : RpcMethod.WEB_NOTIFICATIONS_GET,
      key,
      body,
      4096,
      15_000,
    ),
  );
  const enabled = flag(reply["enabled"]);
  if (body && enabled !== (subscription !== null))
    throw new Error("unavailable");
  const value = reply["public_key"];
  return { enabled, publicKey: value === null ? null : text(value) };
}

function decode(value: string | null): Uint8Array<ArrayBuffer> {
  if (value === null || !/^[\w-]{87}$/.test(value))
    throw new Error("unavailable");
  const binary = atob(value.replaceAll("-", "+").replaceAll("_", "/"));
  if (binary.charCodeAt(0) !== 4) throw new Error("unavailable");
  return Uint8Array.from(binary, (c) => c.charCodeAt(0));
}

/** The page is outside this scope, so serviceWorker.ready would never settle. */
async function pushManager(): Promise<PushManager> {
  const registration = await navigator.serviceWorker.register(
    "/assets/notifications.js",
    { scope: SCOPE },
  );
  if (registration.active === null) {
    const worker = registration.installing ?? registration.waiting;
    if (worker === null) throw new Error("unavailable");
    while (worker.state !== "activated") {
      if (worker.state === "redundant") throw new Error("unavailable");
      await new Promise<void>((resolve) => {
        worker.addEventListener(
          "statechange",
          () => {
            resolve();
          },
          { once: true },
        );
      });
    }
  }
  return registration.pushManager;
}

async function unsubscribe(): Promise<void> {
  const registration = await navigator.serviceWorker.getRegistration(SCOPE);
  // getRegistration also matches workers with a broader scope.
  if (registration?.scope !== new URL(SCOPE, location.origin).href) return;
  // A preview in the notification tray can outlive its subscription.
  if ("getNotifications" in registration) {
    const alerts = await registration.getNotifications().catch(() => []);
    for (const alert of alerts) alert.close();
  }
  const subscription = await registration.pushManager.getSubscription();
  await subscription?.unsubscribe();
}

/** Either side can stop delivery. A later check retries any stale registration. */
async function stop(key: string): Promise<void> {
  const [browser, server, preference] = await Promise.allSettled([
    unsubscribe(),
    key === "" ? undefined : engine(key, null),
    Promise.resolve().then(() => {
      localStorage.removeItem(PREFERENCE);
    }),
  ]);
  if (
    preference.status === "rejected" ||
    (browser.status === "rejected" &&
      (key === "" || server.status === "rejected"))
  ) {
    throw new Error("unavailable");
  }
}

function matches(subscription: PushSubscription, key: Uint8Array): boolean {
  const { applicationServerKey } = subscription.options;
  if (applicationServerKey === null) return false;
  const old = new Uint8Array(applicationServerKey);
  return old.length === key.length && old.every((byte, i) => byte === key[i]);
}

async function sync(key: string, enable: boolean): Promise<boolean> {
  const saved = localStorage.getItem(PREFERENCE);
  const device = await fingerprint(key);
  const optedIn = saved === device;
  if (optedIn && Notification.permission !== "granted") {
    await stop(key);
    if (Notification.permission === "denied" || enable)
      throw new Error("denied");
    return false;
  }
  const { enabled, publicKey } = await engine(key);
  engineAvailable = publicKey !== null;
  if (!enable && !optedIn && saved === null) {
    if (enabled) await stop(key);
    else await unsubscribe();
  }
  const applicationServerKey = decode(publicKey);
  if (Notification.permission === "denied") throw new Error("denied");
  if (!enable && !optedIn) return false;
  if (Notification.permission !== "granted") throw new Error("denied");
  const manager = await pushManager();
  let subscription = await manager.getSubscription();
  // The engine forgets endpoints rejected by the push service. Do not just
  // hand the same stale one back, even when the browser still has it.
  if (
    subscription &&
    (!enabled ||
      !optedIn ||
      !matches(subscription, applicationServerKey) ||
      (subscription.expirationTime !== null &&
        subscription.expirationTime <= Date.now()))
  ) {
    await subscription.unsubscribe();
    subscription = null;
  }
  if (!subscription) {
    const options = { userVisibleOnly: true, applicationServerKey };
    // Push permission can differ from permission to display a notification.
    // A background check must never cause subscribe() to ask for either.
    if (!enable && (await manager.permissionState(options)) !== "granted") {
      await stop(key);
      throw new Error("denied");
    }
    subscription = await manager.subscribe(options);
  }
  try {
    // A browser can replace its subscription without notifying this page.
    await engine(key, subscription);
    if (!optedIn) localStorage.setItem(PREFERENCE, device);
    return true;
  } catch (error) {
    // If a new opt-in failed, even a lost response must not leave it on.
    if (!optedIn) await stop(key);
    throw error;
  }
}

/** Browser errors may include a subscription URL. Expose only the recovery category. */
function pushError(error: unknown): Error {
  const denied =
    (error instanceof Error && error.message === "denied") ||
    (error instanceof DOMException && error.name === "NotAllowedError");
  return new Error(denied ? "denied" : "unavailable");
}

let pending = Promise.resolve();
let choice = 0;

/** One subscription per origin. Order checks and edits across tabs when possible. */
async function run<T>(action: () => Promise<T>): Promise<T> {
  if (!browserPushSupported()) throw new Error("unsupported");
  try {
    if ("locks" in navigator)
      return await navigator.locks.request(PREFERENCE, action);
    const next = pending.then(action);
    pending = next.then(
      () => undefined,
      () => undefined,
    );
    return await next;
  } catch (error) {
    throw pushError(error);
  }
}

export function checkBrowserPush(key: string): Promise<boolean> {
  return run(() => sync(key, false));
}

/** Called directly from the switch, before any asynchronous work. */
export async function enableBrowserPush(key: string): Promise<boolean> {
  if (!browserPushSupported()) throw new Error("unsupported");
  if (!engineAvailable) throw new Error("unavailable");
  const current = ++choice;
  if (Notification.permission === "default") {
    let permission: NotificationPermission;
    try {
      permission = await Notification.requestPermission();
    } catch (error) {
      throw pushError(error);
    }
    if (permission !== "granted") throw new Error("denied");
  }
  // A disconnect or replacement may win during the permission prompt or
  // while waiting for the origin's subscription lock.
  if (current !== choice) return false;
  return run(() =>
    current === choice ? sync(key, true) : Promise.resolve(false),
  );
}

/** Another tab now owns the subscription. Cancel only our pending gesture. */
export function cancelPushChoice(): void {
  ++choice;
}

export function disableBrowserPush(key: string): Promise<void> {
  cancelPushChoice();
  return run(() => stop(key));
}
