import { exceedsBytes, MAX_ENABLED_SKILL_BYTES } from "../features/profile/api";
import type { Edit, Skill, SkillVisibility } from "../features/skills/api";
import { BOTS } from "./fixtures";

/**
 * Design preview only: made-up skills, as `/api/skills` answers them, and the
 * profiles of the bots that list them. Changes stay until the frame reloads.
 */

interface Kept extends Skill {
  readonly content: string;
}

/** The versions of a skill, the current one last. */
type Versions = [...Kept[], Kept];

const DAY = 24 * 60 * 60_000;
/** Read once, before the app cleans the address; see `skills`. */
const START = new URLSearchParams(window.location.search).get("skills");

/** What the engine refuses, and with which status. */
const STATUS = { invalid: 400, conflict: 409, limited: 429 } as const;
type Refusal = keyof typeof STATUS;

const refusal = (error: Refusal) =>
  Response.json({ error }, { status: STATUS[error] });

let nextId = 101;

function make(
  owner: number | null,
  title: string,
  summary: string,
  content: string,
  more: Partial<Kept> = {},
  versions = 1,
): Versions {
  const id = nextId++;
  const at = (version: number): Kept => ({
    id,
    version,
    title,
    summary,
    content:
      version === versions
        ? content
        : `${content}\n\n_Draft ${String(version)}_`,
    enabled: version === versions,
    shared: false,
    visibility: "owner",
    bot_ids: null,
    bot_id: owner,
    updated_at: new Date(
      Date.now() - (versions - version + 1) * DAY - id * 60_000,
    ).toISOString(),
    ...more,
  });
  return [
    ...Array.from({ length: versions - 1 }, (_, index) => at(index + 1)),
    at(versions),
  ];
}

const MINUTES = `긴 회의에서 결정 사항과 다음 할 일을 또렷하게 정리해요.

## 정리 순서

1. 회의의 목적과 결론을 먼저 한 문장으로 적는다.
2. 결정한 일과 아직 논의 중인 일을 구분한다.
3. 할 일에는 담당자와 기한을 붙인다. 모르면 확인이 필요하다고 표시한다.

## 결과 형식

핵심 요약 → 결정 사항 → 다음 할 일 순서로 작성한다. 대화에서 확인하지 못한 내용은 덧붙이지 않는다.`;

function fixtures(): Versions[] {
  const shared = {
    shared: true,
    visibility: "all" as const,
    bot_ids: null,
  };
  return [
    make(
      1,
      "회의록 정리",
      "긴 회의에서 결정 사항과 다음 할 일을 정리할 때 사용해요.",
      MINUTES,
      { shared: true, visibility: "selected", bot_ids: [1, 2] },
      3,
    ),
    make(
      2,
      "Meeting minutes",
      "After a meeting, or when notes of one are to be tidied up.",
      "1. List who was there.\n2. Write the decisions first.\n3. Then the open points, each with a name and a date.",
      shared,
      2,
    ),
    make(
      4,
      "여행 경비 정리",
      "출장이나 여행 뒤에 영수증을 표로 정리해 달라고 할 때 사용해요.",
      "1. 영수증마다 날짜, 가게, 금액을 적는다.\n2. 통화가 다르면 결제일 환율로 바꾼다.\n3. 합계를 맨 위에 쓴다.",
      { ...shared, enabled: false },
    ),
    make(
      1,
      "Backup check",
      "When a backup may have failed, or before a risky change on the host.",
      "1. Read the last three backup reports.\n2. Compare the sizes.\n3. Say which one to restore from.",
    ),
    make(
      1,
      "Meeting minutes",
      "After the operations standup.",
      "Only the open incidents, newest first.",
    ),
    make(
      2,
      "차분한 이메일 쓰기",
      "답장을 짧고 명확하게 다듬을 때 사용해요.",
      "1. 목적을 먼저 적는다.\n2. 요청과 다음 할 일을 분명히 한다.",
      {
        shared: true,
        visibility: "selected",
        bot_ids: [1, 2],
        enabled: false,
      },
    ),
    make(
      1,
      "Incident handbook",
      "During an incident.",
      "Write down what you see, with the time.\n\n".repeat(220),
      { enabled: false },
    ),
    ...(START === "many"
      ? Array.from({ length: 113 }, (_, index) => sample(index))
      : []),
  ];
}

const SAMPLES: readonly (readonly [title: string, summary: string])[] = [
  ["릴리스 노트 초안", "배포 전에 바뀐 점을 모을 때"],
  ["버그 제보 분류", "새 제보의 심각도를 정할 때"],
  ["주간 보고 요약", "금요일 보고를 만들 때"],
  ["백업 확인", "밤사이 백업이 끝났는지 볼 때"],
  ["고객 문의 답변", "자주 묻는 질문에 답할 때"],
  ["블로그 글 다듬기", "초안의 문장을 고칠 때"],
  ["배포 점검표", "배포 직전에 확인할 때"],
  ["설문 결과 요약", "응답을 주제별로 묶을 때"],
  ["Slide outline", "Before the slides of a talk are written."],
  ["Link check", "When pages may point to addresses that are gone."],
  ["디자인 시안 초안", "새 화면의 방향을 잡을 때"],
  ["월간 예산 요약", "지출을 항목별로 볼 때"],
  ["접근성 정리", "화면을 키보드로 쓸 수 있는지 볼 때"],
  [
    "여러 나라의 휴일과 시차를 함께 살펴 회의 시간을 제안하고 초대장까지 준비하기",
    "참석자가 서로 다른 시간대에 있어서 모두에게 무리 없는 시간을 찾아야 할 때",
  ],
];
const WHERE = ["", "팀용", "고객용", "모바일", "분기", "신입용", "초안"];

/** One of many made-up skills, each with other bots, dates and state. */
function sample(index: number): Versions {
  const [title, summary] = SAMPLES[index % SAMPLES.length] ?? ["", ""];
  const kind = Math.floor(index / SAMPLES.length);
  const where = WHERE[kind % WHERE.length] ?? "";
  const round = Math.floor(kind / WHERE.length);
  const owner = (index % BOTS.length) + 1;
  const visibility: SkillVisibility =
    index % 4 === 1 ? "all" : index % 4 === 3 ? "selected" : "owner";
  return make(
    index % 37 === 12 ? null : owner,
    [title, where, round === 0 ? "" : String(round + 1)]
      .filter(Boolean)
      .join(" "),
    summary,
    "1. 필요한 내용을 모은다.\n2. 짧게 정리한다.",
    {
      enabled: index % 4 !== 2,
      visibility,
      shared: visibility !== "owner",
      bot_ids:
        visibility === "selected"
          ? BOTS.slice(0, 1 + (index % 5)).map((bot) => bot.id)
          : null,
      updated_at: new Date(Date.now() - index * 0.8 * DAY).toISOString(),
    },
  );
}

let kept: Versions[] | null = null;

const all = () => (kept ??= START === "empty" ? [] : fixtures());
const current = (versions: Versions): Kept => versions.at(-1) ?? versions[0];
const lower = ({ title }: Skill) => title.toLowerCase();

function listed(found: readonly Kept[], from: number, limit: number) {
  return { total: found.length, items: found.slice(from, from + limit) };
}

function history(versions: Versions, from: number, limit: number) {
  return listed([...versions].reverse(), from, limit);
}

const reaches = (skill: Skill, bot: number) =>
  skill.visibility === "all" ||
  skill.bot_id === bot ||
  skill.bot_ids?.includes(bot) === true;

const isTaken = (skill: Kept, owner = skill.bot_id) =>
  all()
    .map(current)
    .some(
      (other) =>
        other.id !== skill.id &&
        lower(other) === lower(skill) &&
        other.shared === skill.shared &&
        (skill.shared || other.bot_id === owner),
    );

type Request = Edit & {
  readonly op: string;
  readonly id: number;
  readonly version?: number;
  readonly offset: number;
  readonly limit: number;
  readonly shared?: boolean;
  readonly visibility?: SkillVisibility;
  readonly bot_ids?: readonly number[];
  readonly include_private?: boolean;
  readonly enabled?: boolean;
  readonly bot_id?: number;
  readonly section?: string;
  readonly q?: string;
  readonly sort?: "title" | "updated";
  readonly server?: string;
  readonly username?: string;
  readonly password?: string;
  readonly action?: string;
  readonly skills?: readonly {
    readonly id: number;
    readonly version: number;
  }[];
};

function parse(body: BodyInit | null | undefined): Request | null {
  return typeof body === "string" ? (JSON.parse(body) as Request) : null;
}

/** Changes one skill, or says why not; a deleted one leaves nothing. */
function apply(request: Request): Kept | null | Refusal {
  const { op, id, version } = request;
  const versions = all().find((entry) => current(entry).id === id);
  if (versions === undefined) return "invalid";
  const now = current(versions);
  if (version !== now.version) return "conflict";
  if (op === "delete") {
    kept = all().filter((entry) => entry !== versions);
    return null;
  }
  let next: Kept;
  switch (op) {
    case "enable":
    case "disable":
      next = { ...now, enabled: op === "enable" };
      break;
    case "promote":
      next = { ...now, shared: true, visibility: "all", bot_ids: null };
      break;
    case "demote": {
      const owner = request.bot_id ?? now.bot_id;
      if (!BOTS.some((bot) => bot.id === owner)) return "invalid";
      next = {
        ...now,
        shared: false,
        visibility: "owner",
        bot_ids: null,
        bot_id: owner,
      };
      break;
    }
    case "visibility": {
      const visibility = request.visibility;
      if (
        visibility === undefined ||
        (visibility === "owner" && now.bot_id === null) ||
        (visibility === "selected" &&
          (request.bot_ids === undefined ||
            request.bot_ids.length > 256 ||
            new Set(request.bot_ids).size !== request.bot_ids.length ||
            request.bot_ids.some((id) => !BOTS.some((bot) => bot.id === id))))
      )
        return "invalid";
      next = {
        ...now,
        shared: visibility !== "owner",
        visibility,
        bot_ids: visibility === "selected" ? (request.bot_ids ?? []) : null,
      };
      break;
    }
    case "update":
      next = {
        ...now,
        title: request.title ?? now.title,
        summary: request.summary ?? now.summary,
        content: request.content ?? now.content,
        enabled: request.enabled === true,
        version: now.version + 1,
        updated_at: new Date().toISOString(),
      };
      break;
    default:
      return "invalid";
  }
  if (
    (next.enabled || next.shared) &&
    exceedsBytes(next.content, MAX_ENABLED_SKILL_BYTES)
  )
    return "limited";
  if (op !== "enable" && op !== "disable" && isTaken(next)) return "conflict";
  if (op === "update") versions.push(next);
  else versions[versions.length - 1] = next;
  return next;
}

/** Does the same to each skill; those refused stay as they are. */
function batch(request: Request) {
  const { action, skills = [], visibility, bot_ids } = request;
  if (action === undefined || skills.length === 0 || skills.length > 100)
    return refusal("invalid");
  const items: Kept[] = [];
  const failed: { readonly id: number; readonly error: Refusal }[] = [];
  for (const { id, version } of skills) {
    const result = apply({
      op: action,
      id,
      version,
      offset: 0,
      limit: 0,
      ...(visibility === undefined ? {} : { visibility }),
      ...(bot_ids === undefined ? {} : { bot_ids }),
    });
    if (typeof result === "string") failed.push({ id, error: result });
    else if (result !== null) items.push(result);
  }
  return { items, failed };
}

/**
 * Answers `/api/skills`; undefined for what the preview refuses. The query
 * `skills=empty` starts without any, `skills=many` with more than a page, and
 * `skills=failed` never loads.
 */
export function skills(body: BodyInit | null | undefined): unknown {
  const request = parse(body);
  if (request === null || START === "failed") return undefined;
  const { op, id, version, offset, limit } = request;
  if (op === "list") {
    const q = request.q?.trim().toLowerCase() ?? "";
    const matching = all()
      .map(current)
      .filter(
        (skill) =>
          (request.include_private === true || skill.shared) &&
          (request.visibility === undefined ||
            skill.visibility === request.visibility) &&
          (request.bot_id === undefined || reaches(skill, request.bot_id)) &&
          (q === "" ||
            [skill.title, skill.summary, skill.content].some((part) =>
              part.toLowerCase().includes(q),
            ) ||
            BOTS.some(
              (bot) =>
                reaches(skill, bot.id) && bot.name.toLowerCase().includes(q),
            )),
      )
      .sort((a, b) =>
        request.sort === "updated"
          ? b.updated_at.localeCompare(a.updated_at) || b.id - a.id
          : a.title.localeCompare(b.title) || a.id - b.id,
      );
    const enabled = matching.filter((skill) => skill.enabled).length;
    return {
      ...listed(
        request.enabled === undefined
          ? matching
          : matching.filter((skill) => skill.enabled === request.enabled),
        offset,
        limit,
      ),
      enabled,
      disabled: matching.length - enabled,
    };
  }
  if (op === "batch") return batch(request);
  if (op === "create") {
    const visibility =
      request.visibility ?? (request.shared === true ? "all" : "owner");
    if (
      (visibility !== "all" &&
        !BOTS.some((bot) => bot.id === request.bot_id)) ||
      (visibility === "selected" &&
        (request.bot_ids === undefined ||
          request.bot_ids.length > 256 ||
          new Set(request.bot_ids).size !== request.bot_ids.length ||
          request.bot_ids.some((id) => !BOTS.some((bot) => bot.id === id))))
    )
      return refusal("invalid");
    const made = make(
      request.bot_id ?? null,
      request.title ?? "",
      request.summary ?? "",
      request.content ?? "",
      {
        shared: visibility !== "owner",
        visibility,
        bot_ids: visibility === "selected" ? (request.bot_ids ?? []) : null,
        enabled: request.enabled === true,
        updated_at: new Date().toISOString(),
      },
    );
    if (isTaken(current(made))) return refusal("conflict");
    all().push(made);
    return current(made);
  }
  const versions = all().find((entry) => current(entry).id === id);
  if (versions === undefined) return refusal("invalid");
  const now = current(versions);
  if (op === "history") return history(versions, offset, limit);
  if (op === "read") {
    const found =
      version === undefined || version === now.version
        ? now
        : versions.find((entry) => entry.version === version);
    return found === undefined
      ? refusal("invalid")
      : {
          ...found,
          visibility: now.visibility,
          bot_ids: now.bot_ids,
          shared: now.shared,
          bot_id: now.bot_id,
          enabled: found === now && now.enabled,
          current_version: now.version,
        };
  }
  const result = apply(request);
  return typeof result === "string" ? refusal(result) : (result ?? {});
}

const NOTE = {
  summary: "",
  status: "active",
  version: 1,
  tags: [],
  links: [],
  backlinks: [],
  related: [],
  content: "",
  skill: false,
  created_at: new Date(Date.now() - 30 * DAY).toISOString(),
  updated_at: new Date(Date.now() - 2 * DAY).toISOString(),
};

function documentOf(skill: Kept) {
  return {
    ...NOTE,
    ...skill,
    role: null,
    skill: true,
  };
}

interface Proxy {
  readonly server: string;
  readonly username: string;
  readonly has_password: boolean;
}

/** The browser proxies by bot; a password is only ever known to be there. */
const proxies = new Map<number, Proxy>([
  [
    2,
    {
      server: "http://proxy.example.com:8080",
      username: "maple",
      has_password: true,
    },
  ],
]);

/** A bot's browser proxy, after the change if `request` is one. */
function proxyOf(request: Request): Proxy | Response {
  const { op, bot_id: bot = 0, server = "", username = "", password } = request;
  const now = proxies.get(bot) ?? {
    server: "",
    username: "",
    has_password: false,
  };
  if (op === "proxy") return now;
  if (
    password === undefined &&
    now.has_password &&
    (server !== now.server || username !== now.username)
  )
    return refusal("invalid");
  const next = {
    server,
    username,
    has_password: password === undefined ? now.has_password : password !== "",
  };
  proxies.set(bot, next);
  return next;
}

/**
 * Answers what a bot's profile reads, and its browser proxy; undefined for
 * its other changes.
 */
export function botProfile(body: BodyInit | null | undefined): unknown {
  const request = parse(body);
  if (request === null) return undefined;
  const { op, bot_id: bot, id, version, offset, limit } = request;
  if (op === "proxy" || op === "save_proxy") return proxyOf(request);
  if (op === "photo") return { photo: "", look: "" };
  if (op === "get") {
    return {
      name: BOTS.find((entry) => entry.id === bot)?.name ?? "Bot",
      bio: "Made up for the design preview.",
      photo: "",
      look: "",
      created_at: NOTE.created_at,
      soul: { ...NOTE, id: 11, title: "SOUL", role: "soul" },
      memory: { ...NOTE, id: 12, title: "MEMORY", role: "memory" },
      user: { ...NOTE, id: 13, title: "USER", role: "user" },
    };
  }
  const mine = all()
    .map(current)
    .filter((skill) => bot !== undefined && reaches(skill, bot));
  if (op === "list" && request.section === "skills") {
    const names = new Set(
      mine.filter((skill) => !skill.shared && skill.enabled).map(lower),
    );
    const q = request.q?.toLowerCase() ?? "";
    const { total, items } = listed(
      mine.filter((skill) =>
        [skill.title, skill.summary, skill.content].some((part) =>
          part.toLowerCase().includes(q),
        ),
      ),
      offset,
      limit,
    );
    return {
      total,
      items: items.map((skill) => ({
        ...documentOf(skill),
        snippet: "",
        overridden: skill.shared && names.has(lower(skill)),
      })),
    };
  }
  if (op === "list" || op === "activity") return { total: 0, items: [] };
  const versions = all().find((entry) => current(entry).id === id);
  if (
    versions === undefined ||
    !mine.some((skill) => skill.id === current(versions).id)
  )
    return undefined;
  switch (op) {
    case "read": {
      const found =
        version === undefined
          ? current(versions)
          : versions.find((entry) => entry.version === version);
      return (
        found &&
        documentOf({
          ...found,
          shared: current(versions).shared,
          visibility: current(versions).visibility,
          bot_ids: current(versions).bot_ids,
          bot_id: current(versions).bot_id,
          enabled: found === current(versions) && found.enabled,
        })
      );
    }
    case "history":
      return history(versions, offset, limit);
    case "sources":
      return { items: [] };
    default:
      return undefined;
  }
}
