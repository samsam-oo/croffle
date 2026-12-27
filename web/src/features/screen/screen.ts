/**
 * Live screen of a node through the engine relay `GET /api/nodes/{id}/screen`
 * (ADR 0017 item 7). The socket speaks `croffle.v1` until the engine sends
 * the binary message `ready`; from then on every message is raw RFB, so the
 * open socket is handed to noVNC in the same message callback and no byte of
 * the server greeting is lost. The device key travels only in the first
 * frame, never in the URL.
 */
import { fromBinary } from "@bufbuild/protobuf";
import type RFB from "@novnc/novnc";

import {
  type Envelope,
  EnvelopeSchema,
} from "../../generated/croffle/v1/envelope_pb";
import { PROTOCOL, authenticateFrame } from "../connection";

/** Switch from `croffle.v1` to raw RFB, sent once by the engine. */
const READY = new TextEncoder().encode("ready");
/** Largest refusal decoded before `ready`; an `Error` envelope is tiny. */
const MAX_REFUSAL = 1024;
/** Desktop names the built-in screens send in `ServerInit`. */
const MAC_DESKTOP = "croffle macOS";
const WINDOWS_DESKTOP = "croffle Windows";
/**
 * X11 `VoidSymbol`. Release lets go of all held inputs. Windows also
 * waits for its press before accepting any takeover input.
 */
const TAKEOVER_KEY = 0x00ff_ffff;

export type Credential = "username" | "password";

export type ScreenPhase =
  | { readonly kind: "loading" }
  | { readonly kind: "connecting" }
  | { readonly kind: "handshake" }
  | { readonly kind: "credentials"; readonly fields: readonly Credential[] }
  | { readonly kind: "live" }
  | { readonly kind: "ended" }
  /** Another device views the screen; nothing is wrong. */
  | { readonly kind: "busy"; readonly reason: string }
  | { readonly kind: "failed"; readonly reason: string };

export interface ScreenSession {
  /** Sends keyboard and pointer input to the node when `true`. */
  setInteractive: (interactive: boolean) => void;
  focus: () => void;
  /** Answers a VNC credential request; nothing is kept. */
  sendCredentials: (credentials: Partial<Record<Credential, string>>) => void;
  close: () => void;
}

type Viewer = typeof RFB;

let viewer: Promise<Viewer> | null = null;

/** Loads noVNC once, on first use; a failed load is retried next time. */
export function loadViewer(): Promise<Viewer> {
  viewer ??= import("@novnc/novnc").then(
    (module) => module.default,
    (error: unknown) => {
      viewer = null;
      throw error;
    },
  );
  return viewer;
}

/** Same-origin `ws:` or `wss:` URL of the screen relay of `nodeId`. */
export function screenUrl(nodeId: number, base: string): string {
  const url = new URL(`/api/nodes/${String(nodeId)}/screen`, base);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url.href;
}

/** Whether `data` is the engine's binary `ready`. */
export function isReady(data: unknown): boolean {
  if (!(data instanceof ArrayBuffer) || data.byteLength !== READY.length) {
    return false;
  }
  const bytes = new Uint8Array(data);
  return READY.every((byte, index) => bytes[index] === byte);
}

function refusalReason(code: string): string {
  switch (code) {
    case "unauthorized":
      return "This device is no longer paired.";
    case "forbidden":
      return "This node does not allow screen viewing.";
    case "unavailable":
      return "The node is offline or does not offer its screen.";
    case "limited":
      return "Too many attempts. Try again shortly.";
    default:
      return "The engine refused the screen request.";
  }
}

const UNEXPECTED = "The engine sent an unexpected reply.";

function refusal(data: unknown): ScreenPhase {
  const unexpected: ScreenPhase = { kind: "failed", reason: UNEXPECTED };
  if (!(data instanceof ArrayBuffer) || data.byteLength > MAX_REFUSAL) {
    return unexpected;
  }
  let envelope: Envelope;
  try {
    envelope = fromBinary(EnvelopeSchema, new Uint8Array(data));
  } catch {
    return unexpected;
  }
  if (envelope.payload.case !== "error") {
    return unexpected;
  }
  const { code } = envelope.payload.value;
  return code === "conflict"
    ? { kind: "busy", reason: "Another device is viewing this screen." }
    : { kind: "failed", reason: refusalReason(code) };
}

function detach(socket: WebSocket) {
  socket.onopen = null;
  socket.onmessage = null;
  socket.onclose = null;
  socket.onerror = null;
}

/**
 * Fits the picture of `rfb` to `target`, again in the same frame `target`
 * changes size: noVNC alone does so a frame later. It measures its element as
 * it shows, so nothing around the canvas may be scaled, not even on the way
 * between two sizes (see useScreenZoom). Returns what ends it.
 */
function fitPicture(rfb: RFB, target: HTMLElement): () => void {
  const fit = () => {
    // Setting it measures anew, also when it is on already.
    rfb.scaleViewport = true;
  };
  fit();
  if (typeof ResizeObserver === "undefined") {
    return () => undefined;
  }
  const observer = new ResizeObserver(fit);
  observer.observe(target);
  return () => {
    observer.disconnect();
  };
}

/**
 * Opens the screen of `nodeId` into `target`, view-only until
 * `setInteractive(true)`. noVNC is loaded before the socket opens. Every
 * state change goes to `onPhase` until the session ends or `close` is
 * called.
 */
export function openScreen({
  nodeId,
  deviceKey,
  target,
  onPhase,
  base = window.location.href,
  load = loadViewer,
}: {
  readonly nodeId: number;
  readonly deviceKey: string;
  readonly target: HTMLElement;
  readonly onPhase: (phase: ScreenPhase) => void;
  readonly base?: string;
  readonly load?: () => Promise<Viewer>;
}): ScreenSession {
  let closed = false;
  let socket: WebSocket | null = null;
  let client: RFB | null = null;
  let interactive = false;
  let builtIn: string | null = null;
  let failure: string | null = null;
  /** Keysyms of the keys held down on the node, by physical key. */
  const held = new Map<string, number>();

  const report = (phase: ScreenPhase) => {
    if (!closed) {
      onPhase(phase);
    }
  };

  /**
   * Releases the keys still held. noVNC drops the releases of its own once
   * view-only or disconnecting, so a key held then (Shift of Shift+Esc)
   * would stay down on the node; this goes first.
   */
  const releaseKeys = (rfb: RFB) => {
    for (const [code, keysym] of held) {
      rfb.sendKey(keysym, code, false);
    }
  };

  const stop = () => {
    closed = true;
    if (client !== null) {
      // The built-in screen lets go of everything when its stream ends.
      if (builtIn === null) {
        releaseKeys(client);
      }
      client.disconnect();
    } else if (socket !== null) {
      detach(socket);
      socket.close();
    }
    client = null;
    socket = null;
  };

  const end = (phase: ScreenPhase) => {
    report(phase);
    stop();
  };

  const fail = (reason: string) => {
    end({ kind: "failed", reason });
  };

  /** Ends after noVNC disconnected on its own; the socket is closed. */
  const finish = (phase: ScreenPhase) => {
    report(phase);
    closed = true;
    client = null;
    socket = null;
  };

  const handOff = (Rfb: Viewer, ws: WebSocket) => {
    detach(ws);
    let rfb: RFB;
    try {
      rfb = new Rfb(target, ws, { shared: true });
    } catch {
      fail("The screen viewer could not start.");
      return;
    }
    client = rfb;
    // noVNC sends every key of its keyboard through `sendKey` and has no
    // call that releases them, so what is held is noted on the way.
    const sendKey = rfb.sendKey.bind(rfb);
    rfb.sendKey = (keysym, code, down) => {
      if (code !== null && down === true) {
        held.set(code, keysym);
      } else if (code !== null && down === false) {
        held.delete(code);
      }
      sendKey(keysym, code, down);
    };
    rfb.viewOnly = !interactive;
    const endFit = fitPicture(rfb, target);
    // The monitor behind shows around a picture of another shape.
    rfb.background = "transparent";
    rfb.addEventListener("desktopname", (event) => {
      const { name } = event.detail;
      builtIn = name === MAC_DESKTOP || name === WINDOWS_DESKTOP ? name : null;
    });
    rfb.addEventListener("connect", () => {
      report({ kind: "live" });
    });
    rfb.addEventListener("credentialsrequired", (event) => {
      const types = event.detail.types;
      const fields = types.filter(
        (type): type is Credential =>
          type === "username" || type === "password",
      );
      if (fields.length === 0 || fields.length !== types.length) {
        fail("This VNC server asks for a login croffle does not support.");
        return;
      }
      report({ kind: "credentials", fields });
    });
    rfb.addEventListener("securityfailure", () => {
      failure = "The VNC server refused the login.";
    });
    rfb.addEventListener("disconnect", (event) => {
      endFit();
      const reason =
        failure ?? (event.detail.clean ? null : "The screen stream broke off.");
      finish(reason === null ? { kind: "ended" } : { kind: "failed", reason });
    });
    report({ kind: "handshake" });
  };

  load().then(
    (Rfb) => {
      if (closed) {
        return;
      }
      report({ kind: "connecting" });
      const ws = new WebSocket(screenUrl(nodeId, base), PROTOCOL);
      socket = ws;
      ws.binaryType = "arraybuffer";
      ws.onopen = () => {
        ws.send(authenticateFrame(deviceKey, 0n));
      };
      ws.onmessage = (event: MessageEvent) => {
        const data: unknown = event.data;
        if (isReady(data)) {
          handOff(Rfb, ws);
        } else {
          end(refusal(data));
        }
      };
      ws.onclose = () => {
        fail("The engine closed the screen stream.");
      };
    },
    () => {
      fail("The screen viewer could not load. Reload the page to try again.");
    },
  );

  return {
    setInteractive(value) {
      if (client !== null) {
        if (interactive && !value) {
          if (builtIn !== null) {
            client.sendKey(TAKEOVER_KEY, "Unidentified", false);
          } else {
            releaseKeys(client);
          }
        }
        client.viewOnly = !value;
        if (!interactive && value && builtIn === WINDOWS_DESKTOP) {
          client.sendKey(TAKEOVER_KEY, "Unidentified", true);
        }
      }
      interactive = value;
    },
    focus() {
      client?.focus({ preventScroll: true });
    },
    sendCredentials(credentials) {
      if (client !== null && !closed) {
        client.sendCredentials(credentials);
        report({ kind: "handshake" });
      }
    },
    close() {
      if (!closed) {
        stop();
      }
    },
  };
}
