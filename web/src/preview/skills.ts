import { exceedsBytes, MAX_ENABLED_SKILL_BYTES } from "../features/profile/api";
import type { Edit, Skill } from "../features/skills/api";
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
  owner: number,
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

const RELEASE = `1. Collect the merged changes since the last tag.
2. Group them into **New**, **Fixed** and **Changed**.
3. Write one short sentence for each, for people who use the app.

\`\`\`sh
git log --oneline v1.4.0..HEAD
\`\`\`

- Leave out internal clean-ups.
- Ask before you publish.`;

function fixtures(): Versions[] {
  const shared = { shared: true };
  return [
    make(
      1,
      "Release notes",
      "When someone asks what changed in a release, or for its notes.",
      RELEASE,
      shared,
      13,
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
    const shared = all()
      .map(current)
      .filter((skill) => skill.shared)
      .sort((a, b) => a.title.localeCompare(b.title) || a.id - b.id);
    return listed(shared, offset, limit);
  }
  if (op === "create") {
    const made = make(
      request.bot_id ?? 1,
      request.title ?? "",
      request.summary ?? "",
      request.content ?? "",
      {
        shared: request.shared === true,
        enabled: request.enabled === true,
        updated_at: new Date().toISOString(),
      },
    );
    if (request.shared === true && isTaken(current(made)))
      return refusal(409, "conflict");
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
          enabled: found === now && now.enabled,
          current_version: now.version,
        };
  }
  if (version !== now.version) return refusal(409, "conflict");
  if (op === "delete") {
    kept = all().filter((entry) => entry !== versions);
    return {};
  }
  let next = now;
  switch (op) {
    case "enable":
    case "disable":
      next = { ...now, enabled: op === "enable" };
      break;
    case "promote":
      next = { ...now, shared: true };
      break;
    case "demote":
      next = { ...now, shared: false, bot_id: request.bot_id ?? now.bot_id };
      break;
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
    .filter((skill) => skill.shared || skill.bot_id === bot);
  if (op === "list" && request.section === "skills") {
    const names = new Set(
      mine.filter((skill) => !skill.shared && skill.enabled).map(lower),
    );
    const { total, items } = listed(mine, offset, limit);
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
  if (versions === undefined) return undefined;
  switch (op) {
    case "read": {
      const found =
        version === undefined
          ? current(versions)
          : versions.find((entry) => entry.version === version);
      return found && documentOf(found);
    }
    case "history":
      return history(versions, offset, limit);
    case "sources":
      return { items: [] };
    default:
      return undefined;
  }
}
