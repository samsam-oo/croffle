import { webcrypto } from "node:crypto";
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  browserPushSupported,
  checkBrowserPush,
  disableBrowserPush,
  enableBrowserPush,
} from "./browserPush";
import { openSecurely, SECURE_ORIGINS } from "./test/origin";

const KEY = "fake-device-key-for-tests-only";
const ENDPOINT = "https://push.example.com/test";
const KEYS = { auth: "fake-auth", p256dh: "fake-key" };

function vapid(byte: number) {
  const bytes = new Uint8Array(65).fill(byte);
  bytes[0] = 4;
  return { bytes, encoded: Buffer.from(bytes).toString("base64url") };
}

function setup(origin: (typeof SECURE_ORIGINS)[number] = SECURE_ORIGINS[0]) {
  openSecurely(origin);
  vi.stubGlobal("crypto", webcrypto);
  vi.stubGlobal("PushManager", vi.fn());
  const permissions = {
    permission: "default" as NotificationPermission,
    requestPermission: vi.fn((): Promise<NotificationPermission> => {
      permissions.permission = "granted";
      return Promise.resolve("granted");
    }),
  };
  vi.stubGlobal("Notification", permissions);

  const browser = { subscription: null as object | null };
  const unsubscribe = vi.fn(() => {
    browser.subscription = null;
    return Promise.resolve(true);
  });
  const manager = {
    permissionState: vi.fn().mockResolvedValue("granted"),
    getSubscription: () => Promise.resolve(browser.subscription),
    subscribe: vi.fn(
      ({ applicationServerKey }: { applicationServerKey: Uint8Array }) => {
        browser.subscription = {
          endpoint: ENDPOINT,
          expirationTime: null,
          options: { applicationServerKey: applicationServerKey.buffer },
          toJSON: () => ({
            endpoint: ENDPOINT,
            expirationTime: null,
            keys: KEYS,
          }),
          unsubscribe,
        };
        return Promise.resolve(browser.subscription);
      },
    ),
  };
  const registration = {
    scope: new URL("/assets/", origin).href,
    pushManager: manager,
    getNotifications: vi.fn<() => Promise<{ close: () => void }[]>>(() =>
      Promise.resolve([]),
    ),
    active: {} as object | null,
    installing: Object.assign(new EventTarget(), { state: "installing" }),
  };
  const register = vi.fn().mockResolvedValue(registration);
  vi.stubGlobal("navigator", {
    serviceWorker: {
      register,
      getRegistration: () => Promise.resolve(registration),
    },
  });

  const server = {
    publicKey: vapid(255).encoded as string | null,
    subscription: null as unknown,
    /** The last registration but for its subscription. */
    options: {} as object,
    offline: false,
    loseReply: false,
  };
  const fetch = vi.fn((path: string, init: RequestInit) => {
    if (
      path !== "/api/notifications/web" ||
      new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`
    ) {
      return Promise.resolve(new Response(null, { status: 401 }));
    }
    if (server.offline) return Promise.reject(new Error("offline"));
    if (init.method === "POST" && typeof init.body === "string") {
      const body: unknown = JSON.parse(init.body);
      if (!body || typeof body !== "object" || !("subscription" in body)) {
        return Promise.resolve(new Response(null, { status: 400 }));
      }
      ({ subscription: server.subscription, ...server.options } = body);
      if (server.loseReply) {
        server.offline = true;
        return Promise.reject(new Error("offline"));
      }
    }
    return Promise.resolve(
      Response.json({
        public_key: server.publicKey,
        enabled: server.subscription !== null,
      }),
    );
  });
  vi.stubGlobal("fetch", fetch);
  return {
    permissions,
    browser,
    manager,
    registration,
    register,
    unsubscribe,
    server,
    fetch,
  };
}

afterEach(() => {
  localStorage.clear();
});

describe("browser push", () => {
  it("uses neither the engine nor permission on secure-context HTTP", async () => {
    const { permissions, fetch, register } = setup(SECURE_ORIGINS[1]);
    expect(browserPushSupported()).toBe(false);
    await expect(checkBrowserPush(KEY)).rejects.toThrow("unsupported");
    await expect(enableBrowserPush(KEY)).rejects.toThrow("unsupported");
    await expect(disableBrowserPush(KEY)).rejects.toThrow("unsupported");
    expect(fetch).not.toHaveBeenCalled();
    expect(register).not.toHaveBeenCalled();
    expect(permissions.requestPermission).not.toHaveBeenCalled();
  });

  it("does not contact an engine in an unsupported HTTPS browser", async () => {
    const { fetch } = setup();
    vi.stubGlobal("PushManager", undefined);
    await expect(checkBrowserPush(KEY)).rejects.toThrow("unsupported");
    expect(fetch).not.toHaveBeenCalled();
  });

  it("prompts only on the enabling gesture, waits for activation outside the page's scope, and sends just the subscription", async () => {
    const { permissions, registration, register, manager, server } = setup();
    registration.active = null;
    await expect(checkBrowserPush(KEY)).resolves.toBe(false);
    expect(permissions.requestPermission).not.toHaveBeenCalled();
    expect(register).not.toHaveBeenCalled();
    const enabling = enableBrowserPush(KEY);
    expect(permissions.requestPermission).toHaveBeenCalledOnce();
    await vi.waitFor(() => {
      expect(register).toHaveBeenCalledWith("/assets/notifications.js", {
        scope: "/assets/",
      });
    });
    expect(manager.subscribe).not.toHaveBeenCalled();
    registration.installing.state = "activated";
    registration.installing.dispatchEvent(new Event("statechange"));
    await expect(enabling).resolves.toBe(true);
    expect(manager.subscribe).toHaveBeenCalledWith({
      userVisibleOnly: true,
      applicationServerKey: vapid(255).bytes,
    });
    expect(server.subscription).toEqual({ endpoint: ENDPOINT, keys: KEYS });
    expect(JSON.stringify(localStorage)).not.toContain(KEY);
    expect(JSON.stringify(localStorage)).not.toContain(ENDPOINT);
  });

  it("marks an existing subscription as a phone's at the next check, without prompting again", async () => {
    const { permissions, server, manager } = setup();
    await enableBrowserPush(KEY);
    expect(server.options).toEqual({});
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: media !== "(hover: hover) and (pointer: fine)",
    }));
    await expect(checkBrowserPush(KEY)).resolves.toBe(true);
    expect(server.subscription).toEqual({ endpoint: ENDPOINT, keys: KEYS });
    expect(server.options).toEqual({ push_only: true });
    expect(manager.subscribe).toHaveBeenCalledOnce();
    expect(permissions.requestPermission).toHaveBeenCalledOnce();
    await disableBrowserPush(KEY);
    expect(server.options).toEqual({});
  });

  it("stays off after a dismissal or permission change until explicitly enabled again", async () => {
    const { permissions, server, manager } = setup();
    permissions.requestPermission.mockResolvedValueOnce("default");
    await expect(enableBrowserPush(KEY)).rejects.toThrow("denied");
    await expect(enableBrowserPush(KEY)).resolves.toBe(true);
    permissions.permission = "denied";
    await expect(checkBrowserPush(KEY)).rejects.toThrow("denied");
    expect(server.subscription).toBeNull();
    permissions.permission = "granted";
    await expect(checkBrowserPush(KEY)).resolves.toBe(false);
    expect(manager.subscribe).toHaveBeenCalledOnce();
    expect(permissions.requestPermission).toHaveBeenCalledTimes(2);
  });

  it("renews a changed key, a forgotten endpoint and a vanished browser subscription without prompting", async () => {
    const { permissions, server, manager, browser, unsubscribe } = setup();
    await enableBrowserPush(KEY);
    await expect(checkBrowserPush(KEY)).resolves.toBe(true);
    expect(manager.subscribe).toHaveBeenCalledOnce();
    server.publicKey = vapid(251).encoded;
    await expect(checkBrowserPush(KEY)).resolves.toBe(true);
    expect(manager.subscribe).toHaveBeenLastCalledWith({
      userVisibleOnly: true,
      applicationServerKey: vapid(251).bytes,
    });
    server.subscription = null;
    await expect(checkBrowserPush(KEY)).resolves.toBe(true);
    expect(unsubscribe).toHaveBeenCalledTimes(2);
    browser.subscription = null;
    await expect(checkBrowserPush(KEY)).resolves.toBe(true);
    expect(manager.subscribe).toHaveBeenCalledTimes(4);
    browser.subscription = null;
    manager.permissionState.mockResolvedValue("prompt");
    await expect(checkBrowserPush(KEY)).rejects.toThrow("denied");
    expect(manager.subscribe).toHaveBeenCalledTimes(4);
    expect(permissions.requestPermission).toHaveBeenCalledOnce();
  });

  it("closes a previous pairing's delivered previews when disconnected", async () => {
    const { registration, browser } = setup();
    await enableBrowserPush(KEY);
    const close = vi.fn();
    registration.getNotifications.mockResolvedValueOnce([{ close }]);
    await disableBrowserPush(KEY);
    expect(close).toHaveBeenCalledOnce();
    expect(browser.subscription).toBeNull();
  });

  it("does not resurrect an offline opt-out when the engine still has an endpoint", async () => {
    const { server, browser, manager } = setup();
    await enableBrowserPush(KEY);
    server.offline = true;
    await disableBrowserPush(KEY);
    expect(browser.subscription).toBeNull();
    server.offline = false;
    await expect(checkBrowserPush(KEY)).resolves.toBe(false);
    expect(server.subscription).toBeNull();
    expect(manager.subscribe).toHaveBeenCalledOnce();
  });

  it("does not enable again after disconnect during the permission prompt", async () => {
    const { permissions, register, fetch } = setup();
    const enabling = enableBrowserPush(KEY);
    const disconnect = disableBrowserPush("");
    await expect(enabling).resolves.toBe(false);
    await disconnect;
    expect(register).not.toHaveBeenCalled();
    expect(fetch).not.toHaveBeenCalled();
    expect(permissions.requestPermission).toHaveBeenCalledOnce();
  });

  it("rolls back an opt-in if the POST answer is lost", async () => {
    const { server, browser } = setup();
    server.loseReply = true;
    await expect(enableBrowserPush(KEY)).rejects.toThrow("unavailable");
    expect(browser.subscription).toBeNull();
    server.offline = false;
    server.loseReply = false;
    await expect(checkBrowserPush(KEY)).resolves.toBe(false);
    expect(server.subscription).toBeNull();
  });

  it("does not ask for permission when the engine cannot send Web Push", async () => {
    const { permissions, server } = setup();
    server.publicKey = null;
    await expect(checkBrowserPush(KEY)).rejects.toThrow("unavailable");
    await expect(enableBrowserPush(KEY)).rejects.toThrow("unavailable");
    expect(permissions.requestPermission).not.toHaveBeenCalled();
    server.publicKey = vapid(255).encoded;
    await expect(checkBrowserPush(KEY)).resolves.toBe(false);
  });
});
