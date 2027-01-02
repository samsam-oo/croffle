/**
 * Chat images arrive as bounded raw RPC replies. They live only in page memory
 * while the message that shows them asks for them.
 */
import { useEffect, useRef, useState } from "react";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { picture } from "../browser/session";
import { invoke } from "../connection/domainRpc";
import { RequestError } from "../connection/http";
import { MAX_IMAGE_BYTES, type Engine, type SentImage } from "../connection";
import { dataUrl } from "../connection/dataUrl";
import { keepAs } from "./thumbnails";

const NONE: ReadonlyMap<string, SentImage | null> = new Map();

/** The waits before asking again for what another server has yet to bring. */
const WAITS_MS = [1000, 1000, 2000, 3000, 5000, 8000, 13_000, 21_000];
/** After those it counts as missing, and shows if it comes after all. */
const LATE_MS = 30_000;

/**
 * Why something of a message could not be read is that the engine still gets
 * it from another server.
 */
function isOnItsWay(error: unknown): boolean {
  return error instanceof RequestError && error.status === 409;
}

/**
 * Calls `ask` again as long as what it asks for is on its way from another
 * server, until `signal` ends it. `late` is told once that takes long.
 */
export async function whenThere<T>(
  ask: () => Promise<T>,
  signal: AbortSignal,
  late: () => void,
): Promise<T> {
  for (let tries = 0; ; tries += 1) {
    try {
      return await ask();
    } catch (error) {
      if (!isOnItsWay(error) || signal.aborted) throw error;
    }
    if (tries === WAITS_MS.length) late();
    await new Promise<void>((resolve) => {
      const timer = window.setTimeout(resolve, WAITS_MS[tries] ?? LATE_MS);
      signal.addEventListener(
        "abort",
        () => {
          window.clearTimeout(timer);
          resolve();
        },
        { once: true },
      );
    });
    signal.throwIfAborted();
  }
}

/** Loads image `index` of the event at `cursor`; rejects when it is none. */
export async function chatImage(
  key: string,
  cursor: bigint,
  index: number,
  signal: AbortSignal | null = null,
): Promise<Blob> {
  const response = await invoke(key, RpcMethod.IMAGE_DOWNLOAD, {
    target: cursor,
    index,
    maxBytes: MAX_IMAGE_BYTES,
    ...(signal === null ? {} : { signal }),
  });
  if (response.status === 409) throw new RequestError(409, "conflict");
  if (
    response.status < 200 ||
    response.status >= 300 ||
    response.mime === "" ||
    response.bytes.byteLength > MAX_IMAGE_BYTES
  ) {
    throw new Error("no image");
  }
  // Its type comes from its first bytes, never from what the reply claims.
  const image = picture(response.bytes);
  if (image === null) {
    throw new Error("no image");
  }
  return image;
}

/** Images by where they are, a message's event and an index: `1024:0`. */
interface Pictures {
  /**
   * Each image, null for one that could not be loaded; one still on its way is
   * left out.
   */
  readonly images: ReadonlyMap<string, SentImage | null>;
  /** Loads an image that failed again. */
  readonly retry: (place: string) => void;
}

/**
 * The images at `places`, loaded while `active`. Once it is not, or the caller
 * goes, what is on its way is dropped and what was loaded let go. Another
 * device, event log, or other places start over.
 */
export function usePictures(
  { key, log = 0 }: Pick<Engine, "key" | "log">,
  places: readonly string[],
  active: boolean,
): Pictures {
  const wanted = [...new Set(places)].join(" ");
  const scope =
    active && key !== "" && wanted !== ""
      ? [key, String(log), wanted].join(" ")
      : "";
  const [held, setHeld] = useState({ scope, images: NONE });
  if (held.scope !== scope) {
    setHeld({ scope, images: NONE });
  }
  const load = useRef<((place: string) => void) | null>(null);

  useEffect(() => {
    if (scope === "") {
      return;
    }
    const abort = new AbortController();
    const asked = new Map<string, AbortController>();
    const start = (place: string) => {
      const [cursor = "", index] = place.split(":");
      asked.get(place)?.abort();
      const own = new AbortController();
      asked.set(place, own);
      const signal = AbortSignal.any([abort.signal, own.signal]);
      const settle = (image: SentImage | null) => {
        if (!signal.aborted) {
          setHeld((current) =>
            current.scope === scope
              ? { scope, images: new Map(current.images).set(place, image) }
              : current,
          );
        }
      };
      whenThere(
        () => chatImage(key, BigInt(cursor), Number(index), signal),
        signal,
        () => {
          settle(null);
        },
      )
        .then(async (image) => {
          keepAs(image, `${key}:${String(log)}`, place);
          return { image, url: await dataUrl(image) };
        })
        .then(settle, () => {
          settle(null);
        });
    };
    for (const place of wanted.split(" ")) {
      start(place);
    }
    load.current = start;
    return () => {
      load.current = null;
      abort.abort();
    };
  }, [scope, key, log, wanted]);

  return {
    images: held.scope === scope ? held.images : NONE,
    retry: (place) => {
      setHeld((current) => {
        const images = new Map(current.images);
        images.delete(place);
        return { ...current, images };
      });
      load.current?.(place);
    },
  };
}

export interface MessageImages {
  /** As in `Pictures`, each image by its index. */
  readonly images: ReadonlyMap<number, SentImage | null>;
  /** Loads an image that failed again. */
  readonly retry: (index: number) => void;
}

/** The `count` images of the event at `cursor`; see `usePictures`. */
export function useMessageImages(
  engine: Pick<Engine, "key" | "log">,
  cursor: bigint,
  count: number,
  active: boolean,
): MessageImages {
  const places = Array.from(
    { length: count },
    (_, index) => `${String(cursor)}:${String(index)}`,
  );
  const { images, retry } = usePictures(engine, places, active);
  return {
    images: new Map(
      places.flatMap((place, index) => {
        const image = images.get(place);
        return image === undefined ? [] : [[index, image] as const];
      }),
    ),
    retry: (index) => {
      retry(`${String(cursor)}:${String(index)}`);
    },
  };
}
