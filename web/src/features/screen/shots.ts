/**
 * The screenshots the bots of a chat were given as they worked, through the
 * engine socket `GET /api/sessions/{id}/screenshots` (ADR 0086). The device
 * key travels only in the first frame. After the engine's binary `ready`
 * every message is one picture; the engine replays none, and they live only
 * in the memory of this page.
 */
import { useEffect, useState } from "react";

import { t } from "../../i18n";
import { picture } from "../browser/session";
import { type Engine, PROTOCOL, authenticateFrame } from "../connection";
import { isReady } from "./screen";

/** Most screenshots kept; the oldest gives way to a new one. */
export const MAX_SHOTS = 12;
/** Time to reach `ready` before an attempt counts as failed. */
export const CONNECT_TIMEOUT_MS = 15_000;
/** Wait before the second attempt; doubles for each one after it. */
export const RETRY_BASE_MS = 1000;
/**
 * Attempts in a row before giving up, for an engine without this socket,
 * until the chat or the page is shown again or the engine reconnects.
 */
export const MAX_ATTEMPTS = 3;
/** Time a connection has to last for the attempts to count anew. */
export const STEADY_MS = 30_000;

/** Bytes before the picture: its cursor and its source. */
const HEADER = 9;
/** What a picture shows, by its source byte. */
const TITLES = ["screen.computer", "screen.browser"] as const;

const NONE: readonly Shot[] = [];

/** A screenshot as the bot got it. */
export interface Shot {
  /** The `ai_tool` or `approval_requested` event of the action it is from. */
  readonly cursor: bigint;
  /** "Computer" or "Browser", in the language of the moment it is read. */
  readonly title: string;
  /** A `data:` URL; the app's policy allows no `blob:` picture. */
  readonly url: string;
}

/** The message `data` with its picture, or null when it is none. */
function parse(data: unknown): {
  readonly cursor: bigint;
  readonly title: (typeof TITLES)[number];
  readonly image: Blob;
} | null {
  if (!(data instanceof ArrayBuffer) || data.byteLength < HEADER) {
    return null;
  }
  const header = new DataView(data, 0, HEADER);
  const cursor = header.getBigInt64(0);
  const title = TITLES[header.getUint8(8)];
  const image = picture(new Uint8Array(data, HEADER));
  return cursor <= 0n || title === undefined || image === null
    ? null
    : { cursor, title, image };
}

/**
 * Hands each new screenshot of the chat `sessionId` to `onShot` until the
 * returned function is called. It is connected only while the page is
 * visible.
 */
function watch(
  sessionId: bigint,
  deviceKey: string,
  onShot: (shot: Shot) => void,
): () => void {
  const url = new URL(
    `/api/sessions/${String(sessionId)}/screenshots`,
    window.location.href,
  );
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  let socket: WebSocket | null = null;
  /** Ends the attempt under way, or starts the next one. */
  let timer: number | undefined;
  let failures = 0;

  const close = () => {
    window.clearTimeout(timer);
    if (socket !== null) {
      socket.onopen = null;
      socket.onmessage = null;
      socket.onclose = null;
      socket.close();
      socket = null;
    }
  };

  const open = () => {
    const current = new WebSocket(url.href, PROTOCOL);
    socket = current;
    let readyAt: number | null = null;

    const lost = () => {
      close();
      if (readyAt !== null && Date.now() - readyAt >= STEADY_MS) {
        failures = 0;
      }
      failures += 1;
      if (failures < MAX_ATTEMPTS) {
        timer = window.setTimeout(open, RETRY_BASE_MS * 2 ** (failures - 1));
      }
    };

    timer = window.setTimeout(lost, CONNECT_TIMEOUT_MS);
    current.binaryType = "arraybuffer";
    current.onopen = () => {
      current.send(authenticateFrame(deviceKey, 0n));
    };
    current.onmessage = ({ data }: MessageEvent<unknown>) => {
      if (readyAt === null) {
        if (isReady(data)) {
          window.clearTimeout(timer);
          readyAt = Date.now();
        } else {
          lost();
        }
        return;
      }
      const shot = parse(data);
      if (shot === null) {
        // Not what this page speaks; another attempt would not change it.
        close();
        return;
      }
      const { cursor, title, image } = shot;
      const reader = new FileReader();
      reader.onload = () => {
        if (socket === current && typeof reader.result === "string") {
          onShot({
            cursor,
            get title() {
              return t(title);
            },
            url: reader.result,
          });
        }
      };
      reader.readAsDataURL(image);
    };
    current.onclose = lost;
  };

  const follow = () => {
    close();
    failures = 0;
    if (document.visibilityState !== "hidden") {
      open();
    }
  };
  follow();
  document.addEventListener("visibilitychange", follow);
  return () => {
    document.removeEventListener("visibilitychange", follow);
    close();
  };
}

/** `shots` with `shot`, in the order of their events; only the newest stay. */
function keep(shots: readonly Shot[], shot: Shot): readonly Shot[] {
  return [...shots.filter(({ cursor }) => cursor !== shot.cursor), shot]
    .sort((one, other) => (one.cursor < other.cursor ? -1 : 1))
    .slice(-MAX_SHOTS);
}

/**
 * The newest screenshots the bots of the chat `sessionId` got while it was
 * open here, oldest first. Another chat, device, or event log starts over;
 * a lost connection or a hidden page only misses new ones.
 */
export function useScreenshots(
  engine: Engine,
  sessionId: bigint,
): readonly Shot[] {
  const { key, status } = engine;
  const scope = [key, engine.log ?? 0, sessionId].join(":");
  const [held, setHeld] = useState({ scope, shots: NONE });
  if (held.scope !== scope) {
    setHeld({ scope, shots: NONE });
  }
  const watching = status === "online" && key !== "" && sessionId > 0n;

  useEffect(() => {
    if (!watching) {
      return;
    }
    return watch(sessionId, key, (shot) => {
      setHeld((current) =>
        current.scope === scope
          ? { scope, shots: keep(current.shots, shot) }
          : current,
      );
    });
  }, [watching, sessionId, key, scope]);

  return held.shots;
}
