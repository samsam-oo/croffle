/**
 * Small copies of the pictures in a chat. A screenshot of 2600 by 4700 pixels
 * takes 50 MB once it is opened, and WebKit scales all of it down again each
 * time its tile is painted, so a few of them make the chat stall. A tile shows
 * a copy of about its own size instead; the picture itself is opened only in
 * the viewer.
 */
import { useEffect, useState } from "react";

import { dataUrl } from "../connection/dataUrl";

/** What a copy covers in CSS px: every tile, and the height of one alone. */
const WIDTH = 192;
const HEIGHT = 224;
/** Also on a plain screen, whose page may be zoomed in later. */
const MIN_RATIO = 2;

export interface ThumbnailRequest {
  readonly id: number;
  readonly image: Blob;
  /** The least size of the copy, in pixels. */
  readonly width: number;
  readonly height: number;
}

export interface ThumbnailReply {
  readonly id: number;
  /** Null where the picture itself has to do. */
  readonly small: Blob | null;
}

/** The `data:` URL of each copy, or null where the picture itself has to do. */
const known = new WeakMap<Blob, string | null>();
const asked = new WeakMap<Blob, Promise<void>>();
/** How many copies stay for messages scrolled back to. */
const KEPT = 60;
/** The latest copies by what `keepAs` named them, of one event log. */
let kept = { scope: "", urls: new Map<string, string | null>() };
/** The names of pictures whose copy is still to be made. */
const names = new WeakMap<Blob, { scope: string; name: string }>();
/** What the worker still has to answer. */
const jobs = new Map<number, (small: Blob | null) => void>();
let worker: Worker | null = null;
let made = 0;

const canMake = () =>
  typeof Worker !== "undefined" && typeof OffscreenCanvas !== "undefined";

function stop(): void {
  worker?.terminate();
  worker = null;
}

function start(): Worker {
  const started = new Worker(
    new URL("./thumbnail.worker.ts", import.meta.url),
    { type: "module" },
  );
  started.onmessage = ({ data }: MessageEvent<ThumbnailReply>) => {
    jobs.get(data.id)?.(data.small);
    jobs.delete(data.id);
    if (jobs.size === 0) stop();
  };
  started.onerror = started.onmessageerror = () => {
    stop();
    for (const done of jobs.values()) done(null);
    jobs.clear();
  };
  return started;
}

/** Makes the copy of `image` once; `known` has it afterwards. */
function make(image: Blob): Promise<void> {
  const before = asked.get(image);
  if (before !== undefined) return before;
  const ratio = Math.max(MIN_RATIO, window.devicePixelRatio);
  const making = new Promise<Blob | null>((done) => {
    made += 1;
    const request: ThumbnailRequest = {
      id: made,
      image,
      width: WIDTH * ratio,
      height: HEIGHT * ratio,
    };
    jobs.set(request.id, done);
    worker ??= start();
    worker.postMessage(request);
  })
    .then((small) => (small === null ? null : dataUrl(small)))
    .catch(() => null)
    .then((url) => {
      known.set(image, url);
      const named = names.get(image);
      if (named?.scope !== kept.scope) return;
      kept.urls.set(named.name, url);
      const [oldest] = kept.urls.keys();
      if (kept.urls.size > KEPT && oldest !== undefined) {
        kept.urls.delete(oldest);
      }
    });
  asked.set(image, making);
  return making;
}

/**
 * Says that `image` is `name` of the event log `scope`, which is loaded anew
 * each time its message comes back into view, so that its copy is made once.
 */
export function keepAs(image: Blob, scope: string, name: string): void {
  if (kept.scope !== scope) kept = { scope, urls: new Map() };
  const url = kept.urls.get(name);
  if (url === undefined) names.set(image, { scope, name });
  else known.set(image, url);
}

/**
 * The `data:` URL of a small copy of `image`: undefined while it is made, null
 * where the picture itself has to do.
 */
export function useThumbnail(image: Blob): string | null | undefined {
  const [, setMade] = useState<Blob | null>(null);
  const url = canMake() ? known.get(image) : null;
  const wanted = url === undefined;
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    void make(image).then(() => {
      if (current) setMade(image);
    });
    return () => {
      current = false;
    };
  }, [wanted, image]);
  return url;
}
