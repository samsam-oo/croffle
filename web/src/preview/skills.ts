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

const refusal = (status: number, error: string) =>
  Response.json({ error }, { status });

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
      ? Array.from({ length: 60 }, (_, index) =>
          make(
            1,
            `Sample ${String(index + 1).padStart(2, "0")}`,
            "To see how a long list turns its pages.",
            "Nothing to do.",
            shared,
          ),
        )
      : []),
  ];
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
};

function parse(body: BodyInit | null | undefined): Request | null {
  return typeof body === "string" ? (JSON.parse(body) as Request) : null;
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
    const found = all()
      .map(current)
      .filter(
        (skill) =>
          (request.include_private === true || skill.shared) &&
          (q === "" ||
            [skill.title, skill.summary, skill.content].some((part) =>
              part.toLowerCase().includes(q),
            ) ||
            BOTS.some(
              (bot) =>
                (skill.visibility === "all" ||
                  skill.bot_id === bot.id ||
                  skill.bot_ids?.includes(bot.id)) &&
                bot.name.toLowerCase().includes(q),
            )),
      )
      .sort((a, b) => a.title.localeCompare(b.title) || a.id - b.id);
    return listed(found, offset, limit);
  }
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
      return refusal(400, "invalid");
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
    if (isTaken(current(made))) return refusal(409, "conflict");
    all().push(made);
    return current(made);
  }
  const versions = all().find((entry) => current(entry).id === id);
  if (versions === undefined) return refusal(400, "invalid");
  const now = current(versions);
  if (op === "history") return history(versions, offset, limit);
  if (op === "read") {
    const found =
      version === undefined || version === now.version
        ? now
        : versions.find((entry) => entry.version === version);
    return found === undefined
      ? refusal(400, "invalid")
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
  if (version !== now.version) return refusal(409, "conflict");
  if (op === "delete") {
    kept = all().filter((entry) => entry !== versions);
    return {};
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
      if (!BOTS.some((bot) => bot.id === owner)) return refusal(400, "invalid");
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
        return refusal(400, "invalid");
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
      return undefined;
  }
  if (
    (next.enabled || next.shared) &&
    exceedsBytes(next.content, MAX_ENABLED_SKILL_BYTES)
  )
    return refusal(429, "limited");
  if (op !== "enable" && op !== "disable" && isTaken(next))
    return refusal(409, "conflict");
  if (op === "update") versions.push(next);
  else versions[versions.length - 1] = next;
  return next;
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

/** Answers what a bot's profile reads; undefined for its changes. */
export function botProfile(body: BodyInit | null | undefined): unknown {
  const request = parse(body);
  if (request === null) return undefined;
  const { op, bot_id: bot, id, version, offset, limit } = request;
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
    .filter(
      (skill) =>
        skill.visibility === "all" ||
        skill.bot_id === bot ||
        (bot !== undefined && skill.bot_ids?.includes(bot)),
    );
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
