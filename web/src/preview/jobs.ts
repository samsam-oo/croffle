import { locale } from "../i18n";
import type { Job, JobState } from "../features/jobs/jobs";

/**
 * Background commands of the preview: a chat where two run and one ended,
 * with logs that grow, one more in a chat of another folder, and those of two
 * bots in a group: with the longest name, without any, being stopped, and
 * ended in every other way. They take a Stop. `?jobs=done` starts with all of that chat ended. The chat is in
 * the language the page loaded in.
 */

/** The chat they run in, of the bot `JOBS_BOT`. */
export const JOBS_CHAT = 23;
export const JOBS_BOT = 2;
/** A chat of another folder, whose bot is `SNAPSHOT_BOT`. */
export const SNAPSHOT_CHAT = 6;
const SNAPSHOT_BOT = 1;
/** A group chat, and two of its bots. */
export const GROUP_CHAT = 14;
const [GROUP_LEAD, GROUP_MEMBER] = [1, 3];

const LOADED = Date.now();
const SECOND = 1000;
/** Read at once: the app keeps no query in its addresses. */
const OPTIONS = new URLSearchParams(window.location.search);
const DONE = OPTIONS.get("jobs") === "done";
/** An engine without coding sessions, as `./work` has it. */
const CODING = OPTIONS.get("work") !== "off";

const WORDS = {
  en: {
    title: "Launch page review",
    shorten: "Good. Change the button to “Start for free” as well.",
    shortened: "Changed. It fits on one line on phones and desktops.",
    check: "Check every link on the site, and the translations too.",
    checking: "Both are running. I'll tell you once they're done.",
    translated: "No translation is missing.",
    compress: "Compress the 48 images as well.",
    compressing: "I started that too. I'll tell you once it's done.",
    smaller: "The images are 62% smaller.",
    broken: "2 of 312 links are broken. Should I fix them?",
    links: "Check all links on the site",
    images: "Compress 48 images",
    texts: "Check translations",
    snapshots: "Verify snapshots",
    longest: "Compare last night's backups on every machine with the plan.",
    tidy: "Clear old snapshots",
    disk: "Check the disk",
    report: "Send the report",
  },
  ko: {
    title: "출시 페이지 점검",
    shorten: "좋아. 버튼 문구도 ‘무료로 시작하기’로 바꿔 줘.",
    shortened: "바꿨어요. 휴대폰과 데스크톱 모두 한 줄로 잘 들어가요.",
    check: "사이트 전체 링크를 검사하고, 번역 문구도 확인해 줘.",
    checking: "둘 다 시작했어요. 끝나면 알려 드릴게요.",
    translated: "번역 문구는 빠진 곳이 없어요.",
    compress: "이미지 48장도 압축해 줘.",
    compressing: "이미지 압축도 시작했어요. 끝나면 알려 드릴게요.",
    smaller: "이미지 용량이 62% 줄었어요.",
    broken: "링크 312개 중 2개가 깨져 있어요. 바로 고칠까요?",
    links: "사이트 전체 링크 검사",
    images: "이미지 48장 압축",
    texts: "번역 문구 확인",
    snapshots: "스냅샷 확인",
    longest:
      "어젯밤 백업이 모든 컴퓨터에서 끝났는지 계획표와 하나씩 비교하고 빠진 파일과 달라진 파일을 목록으로 정리하기",
    tidy: "오래된 스냅샷 정리",
    disk: "디스크 검사",
    report: "보고서 보내기",
  },
} as const;
const words = WORDS[locale()];

export const JOBS_TITLE = words.title;

/** A command of the preview; its times are in ms before the page loaded. */
interface Sample {
  readonly id: number;
  readonly chat: number;
  readonly bot: number;
  /** Null when the bot gave none. */
  readonly name: string | null;
  readonly command: string;
  readonly started: number;
  /** Null while it runs. */
  readonly ended: number | null;
  /** How it ended; done when left out. */
  readonly end?: JobState;
  /** The line it writes at that time, each second. */
  readonly line: (second: number) => string;
}

const at = (minutes: number, seconds: number) =>
  (minutes * 60 + seconds) * SECOND;

const [LINKS, IMAGES, TEXTS, SNAPSHOTS] = [
  {
    id: 41,
    chat: JOBS_CHAT,
    bot: JOBS_BOT,
    name: words.links,
    command: "pnpm run check:links --site https://example.com --depth 6",
    started: DONE ? at(10, 48) : at(4, 12),
    ended: DONE ? at(4, 10) : null,
    line: (second: number) =>
      second % 90 === 41
        ? `404  /press/kit-${String(second)}`
        : `200  /pages/${String(second)}`,
  },
  {
    id: 43,
    chat: JOBS_CHAT,
    bot: JOBS_BOT,
    name: words.images,
    command: 'for file in images/*.png; do\n  squoosh --webp 80 "$file"\ndone',
    started: DONE ? at(7, 39) : at(1, 3),
    ended: DONE ? at(4, 49) : null,
    line: (second: number) =>
      `images/hero-${String(second).padStart(2, "0")}.png  1.8 MB -> 240 KB`,
  },
  {
    id: 42,
    chat: JOBS_CHAT,
    bot: JOBS_BOT,
    name: words.texts,
    command: "pnpm run check:translations",
    started: DONE ? at(10, 48) : at(4, 11),
    ended: DONE ? at(10, 10) : at(3, 33),
    line: (second: number) => `locales/page-${String(second)}.json  ok`,
  },
  {
    id: 44,
    chat: SNAPSHOT_CHAT,
    bot: SNAPSHOT_BOT,
    name: words.snapshots,
    command: "restic check --read-data",
    started: at(9, 20),
    ended: null,
    line: (second: number) => `pack ${String(second)} read, no errors`,
  },
] as const satisfies readonly Sample[];

const GROUP: readonly Sample[] = (
  [
    [45, GROUP_LEAD, words.longest, at(8, 20), null],
    [46, GROUP_MEMBER, null, at(3, 5), null],
    [47, GROUP_LEAD, words.tidy, at(6, 40), null],
    [48, GROUP_MEMBER, words.disk, at(8, 10), at(7, 0), "failed"],
    [49, GROUP_LEAD, words.report, at(8, 0), at(5, 30), "stopped"],
    [50, GROUP_MEMBER, words.longest, at(7, 30), at(2, 0), "lost"],
  ] as const
).map(([id, bot, name, started, ended, end]) => ({
  id,
  chat: GROUP_CHAT,
  bot,
  name,
  command:
    "journalctl --since yesterday --unit backup.service --no-pager | tail -n 400",
  started,
  ended,
  ...(end === undefined ? {} : { end }),
  line: (second: number) => `line ${String(second)}`,
}));
const SAMPLES: readonly Sample[] = [LINKS, IMAGES, TEXTS, SNAPSHOTS, ...GROUP];

/** How those that were asked to stop ended, by ID. */
const stopped = new Map<number, number>();
const stopping = new Set<number>([47]);

function jobOf({ id, chat, bot, started, ended, end, ...sample }: Sample): Job {
  const stop = stopped.get(id) ?? null;
  return {
    id,
    sessionId: BigInt(chat),
    botId: BigInt(bot),
    state:
      ended !== null
        ? (end ?? "succeeded")
        : stop !== null
          ? "stopped"
          : stopping.has(id)
            ? "stopping"
            : "running",
    // As the engine does, the start of the command stands in for a name.
    name:
      sample.name ??
      (sample.command.length > 60
        ? `${sample.command.slice(0, 59)}…`
        : sample.command),
    startedAtMs: LOADED - started,
    endedAtMs: ended === null ? stop : LOADED - ended,
  };
}

/** As the engine writes one in its answers. */
function answerOf(sample: Sample) {
  const job = jobOf(sample);
  return {
    id: job.id,
    session_id: sample.chat,
    bot_id: sample.bot,
    state: job.state,
    name: job.name,
    started_at_ms: job.startedAtMs,
    ended_at_ms: job.endedAtMs,
  };
}

/** An event of the scene, and how many ms before the page loaded. */
interface Told {
  readonly kind: string;
  readonly text?: string;
  readonly ago: number;
  /** Another bot than the chat's own or lead. */
  readonly bot?: number;
}

function state(sample: Sample, name: JobState): Told {
  const { id, startedAtMs, endedAtMs } = jobOf(sample);
  const ended = name === "running" ? null : endedAtMs;
  return {
    kind: "job_state",
    text: JSON.stringify({
      id,
      state: name,
      ...(sample.name === null ? {} : { name: sample.name }),
      started: startedAtMs,
      ...(ended === null ? {} : { ended }),
    }),
    ago: ended === null ? sample.started : (sample.ended ?? 0),
    bot: sample.bot,
  };
}

/** What a turn logs: `calls` tool calls, `also`, and its reply. */
function turn(
  ago: number,
  calls: number,
  reply: string,
  also: readonly Told[] = [],
): readonly Told[] {
  const step: readonly Told[] = [
    { kind: "ai_tool", text: "/job start", ago },
    { kind: "result", text: "ok", ago },
  ];
  return [
    { kind: "ai_started", ago },
    ...Array.from({ length: calls }, () => step).flat(),
    ...also,
    { kind: "assistant", text: reply, ago },
  ];
}

/** The end of a command and the reply it starts. */
function finish(sample: Sample, reply: string): readonly Told[] {
  const ago = sample.ended ?? 0;
  return [
    state(sample, "succeeded"),
    {
      kind: "job_done",
      text: `Background command ${String(sample.id)} succeeded`,
      ago,
    },
    ...turn(ago, 0, reply),
  ];
}

/** What the chat of the scene logged. */
export const JOBS_LOG: readonly Told[] = [
  { kind: "user", text: words.shorten, ago: LINKS.started + at(2, 0) },
  ...turn(LINKS.started + at(1, 30), 0, words.shortened),
  { kind: "user", text: words.check, ago: LINKS.started + at(0, 5) },
  ...turn(LINKS.started, 2, words.checking, [
    state(LINKS, "running"),
    state(TEXTS, "running"),
  ]),
  ...finish(TEXTS, words.translated),
  { kind: "user", text: words.compress, ago: IMAGES.started + at(0, 5) },
  ...turn(IMAGES.started, 1, words.compressing, [state(IMAGES, "running")]),
  ...(DONE
    ? [...finish(IMAGES, words.smaller), ...finish(LINKS, words.broken)]
    : []),
];

export const SNAPSHOT_LOG: readonly Told[] = [state(SNAPSHOTS, "running")];

export const GROUP_LOG: readonly Told[] = GROUP.map((sample) =>
  state(
    sample,
    sample.end ?? (stopping.has(sample.id) ? "stopping" : "running"),
  ),
).sort((a, b) => b.ago - a.ago);

/** The preview shown, as far as these commands need it. */
export interface JobsDemo {
  readonly cursor: () => bigint;
  readonly add: (chat: number, bot: number, kind: string, text: string) => void;
}

let demo: JobsDemo | null = null;

/** Tells `shown` of a Stop until the returned function is called. */
export function connectJobs(shown: JobsDemo): () => void {
  demo = shown;
  return () => {
    if (demo === shown) demo = null;
  };
}

/** The engine keeps the latest 12 KiB; so many lines show as much here. */
const LINES = 200;

function logOf(sample: Sample) {
  const { startedAtMs, endedAtMs } = jobOf(sample);
  const seconds = Math.floor(((endedAtMs ?? Date.now()) - startedAtMs) / 1000);
  const first = Math.max(0, seconds - LINES);
  return {
    job: answerOf(sample),
    command: sample.command,
    output: Array.from({ length: seconds - first }, (_, index) =>
      sample.line(first + index + 1),
    ).join("\n"),
    cut: first > 0,
    withheld: false,
    online: true,
  };
}

function stop(sample: Sample): void {
  const { id, chat, bot } = sample;
  if (jobOf(sample).state !== "running") return;
  stopping.add(id);
  demo?.add(chat, bot, "job_state", state(sample, "stopping").text ?? "");
  window.setTimeout(() => {
    stopped.set(id, Date.now());
    demo?.add(chat, bot, "job_state", state(sample, "stopped").text ?? "");
  }, 1500);
}

/** Answers `/api/jobs` and what is below it; undefined for anything else. */
export function jobs(
  method: string,
  path: string,
  query: URLSearchParams,
): unknown {
  const [, digits, action] =
    /^\/api\/jobs(?:\/(\d+)(\/stop)?)?$/u.exec(path) ?? [];
  if (digits === undefined) {
    const chat = query.get("session_id");
    return {
      cursor: Number(demo?.cursor() ?? 0n),
      jobs: SAMPLES.filter((sample) =>
        chat === null
          ? jobOf(sample).endedAtMs === null
          : String(sample.chat) === chat,
      ).map(answerOf),
      ...(CODING ? { acp: true } : {}),
    };
  }
  const sample = SAMPLES.find(({ id }) => String(id) === digits);
  if (sample === undefined) {
    return Response.json({ error: "invalid" }, { status: 400 });
  }
  if (action === undefined) return logOf(sample);
  if (method !== "POST") return undefined;
  stop(sample);
  return answerOf(sample);
}
