/** A diagram to draw. */
export interface DrawingRequest {
  /** Mermaid, as written in the message. */
  readonly source: string;
  /** The CSS font family of its labels. */
  readonly font: string;
  /** The width it should try to fit, in CSS px. */
  readonly room: number;
}

/** A diagram as an SVG that has yet to get its colors (`picture`). */
export interface Drawing {
  readonly svg: string;
  /** The size to show it at, in CSS px: its natural one, or a bit less to fit. */
  readonly width: number;
  readonly height: number;
  /** What it is, such as `flowchart` or `sequence`. */
  readonly type: string;
}

type Done = (drawing: Drawing | null) => void;

interface Job {
  readonly request: DrawingRequest;
  /** Who still wants it. */
  readonly waiting: Set<Done>;
}

/** The longest one diagram may take, loading the worker included. */
const TIME_LIMIT_MS = 10_000;
/** How many of the latest drawings are kept, for chats opened again. */
const KEPT = 50;

const kept = new Map<string, Drawing | null>();
/** In order; the first is being drawn. */
const jobs = new Map<string, Job>();
let worker: Worker | null = null;
let timer: number | undefined;

function stop(): void {
  worker?.terminate();
  worker = null;
}

/** Starts on the first job someone still waits for; without one, all ends. */
function next(): void {
  for (const [key, { request, waiting }] of jobs) {
    if (waiting.size > 0) {
      worker ??= start();
      timer = window.setTimeout(fail, TIME_LIMIT_MS);
      worker.postMessage(request);
      return;
    }
    jobs.delete(key);
  }
  stop();
}

function finish(drawing: Drawing | null, keep: boolean): void {
  window.clearTimeout(timer);
  const [first] = jobs;
  if (first === undefined) return;
  const [key, { waiting }] = first;
  jobs.delete(key);
  if (keep) {
    kept.set(key, drawing);
    const [oldest] = kept.keys();
    if (kept.size > KEPT && oldest !== undefined) kept.delete(oldest);
  }
  for (const done of waiting) done(drawing);
  next();
}

/** The worker could not load, or takes too long. */
function fail(): void {
  stop();
  finish(null, false);
}

function start(): Worker {
  const started = new Worker(new URL("./drawing.worker.ts", import.meta.url), {
    type: "module",
  });
  started.onmessage = ({ data }: MessageEvent<Drawing | null>) => {
    finish(data, true);
  };
  started.onerror = started.onmessageerror = fail;
  return started;
}

/**
 * Draws a diagram and hands it to `done`, null if it can't be drawn: at once
 * when it was drawn before, else from a worker, which is loaded only for this
 * and is stopped if the diagram, written by anyone, takes too long. Returns
 * what gives up waiting for it.
 */
export function draw(request: DrawingRequest, done: Done): () => void {
  const key = JSON.stringify(request);
  const known = kept.get(key);
  if (known !== undefined) {
    done(known);
    return () => undefined;
  }
  const job = jobs.get(key) ?? { request, waiting: new Set() };
  job.waiting.add(done);
  if (!jobs.has(key)) {
    jobs.set(key, job);
    if (jobs.size === 1) next();
  }
  return () => {
    job.waiting.delete(done);
  };
}

/** The colors of a drawing, and the design tokens (tokens.css) they are. */
const COLORS = {
  bg: "--background",
  fg: "--foreground",
  muted: "--muted-foreground",
  line: "--muted-foreground",
  surface: "--secondary",
  "surface-alt": "--accent",
  border: "--composer-ring",
  accent: "--state-working",
  critical: "--destructive",
  "series-1": "--state-working",
  "series-2": "--state-waiting",
  "series-3": "--state-done",
  "series-4": "--state-thinking",
  "series-5": "--state-blocked",
  "series-6": "--state-idle",
};

/**
 * The address of `svg` as an image in the colors the page has now. An image
 * runs, loads and links nothing, whatever is in it, and the page's rules on
 * styles don't apply inside. It has a background of its own, so it reads the
 * same over anything.
 */
export function picture(svg: string): string {
  const tokens = getComputedStyle(document.documentElement);
  const colors = Object.entries(COLORS)
    .map(([name, token]) => `--pele-${name}:${tokens.getPropertyValue(token)}`)
    .join(";");
  const start = svg.indexOf(">") + 1;
  return `data:image/svg+xml,${encodeURIComponent(
    `${svg.slice(0, start)}<style>.pele{${colors}}</style><rect width="100%" height="100%" fill="var(--pele-bg)"/>${svg.slice(start)}`,
  )}`;
}
