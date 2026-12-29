import { readChatImport } from "./chatImport";
import { LARGE_HERMES_HINT, readHermesHistory } from "./hermesHistory";
import { readManusPrompts } from "./openManus";
import { isMausNote } from "./openMausBot";

interface ImportedSkill {
  readonly title: string;
  readonly summary: string;
  readonly content: string;
}

export interface ImportedImage {
  readonly mime: "image/png" | "image/jpeg";
  readonly data: string;
}

export interface ImportedMessage {
  readonly role: "user" | "assistant";
  readonly text: string;
  readonly created_at_ms: number;
  readonly images?: readonly ImportedImage[];
}

export interface ImportedChat {
  readonly title: string;
  readonly messages: readonly ImportedMessage[];
}

export interface ImportedNote {
  readonly title: string;
  readonly content: string;
}

/** Only reviewed text goes to the engine; source paths stay in the preview. */
export interface BotImport {
  readonly soul?: string;
  readonly memory?: string;
  readonly skills?: readonly ImportedSkill[];
  readonly chats?: readonly ImportedChat[];
  readonly notes?: readonly ImportedNote[];
}

export type ImportItem =
  | { kind: "soul" | "memory"; source: string; content: string }
  | { kind: "note"; source: string; title: string; content: string }
  | {
      kind: "chat";
      source: string;
      title: string;
      messages: readonly ImportedMessage[];
    }
  | {
      kind: "skill";
      source: string;
      title: string;
      summary: string;
      content: string;
    };

export const MAX_PATHS = 100_000;
const MIB = 1024 * 1024;
const DAILY_NOTE = /^\d{4}-\d{2}-\d{2}[^/]*\.md$/iu;
const NON_CHAT =
  /^(?:auth|auth-profiles|backup|backups|config|credentials|models|openclaw|profiles|secrets|sessions|settings|token|tokens|user)\.jsonl?$/iu;

type InputKind =
  | "soul"
  | "identity"
  | "memory"
  | "note"
  | "skill"
  | "manus"
  | "database"
  | "history";

/** Check a root before removing it from a directory pick, too. */
export function safeImportPath(source: string): boolean {
  return (
    !/\\|\p{Cc}|^\/|\/\/|\/\.|^\.(?!(?:hermes|openclaw)\/)/u.test(source) &&
    !/(?:^|\/)(?:auth|backup|backups|config|credentials|profiles|secrets)\//iu.test(
      source,
    )
  );
}

export function fileKind(
  source: string,
  direct: boolean,
): InputKind | "journal" | null {
  if (!safeImportPath(source)) return null;
  if (direct && (source.startsWith(".") || source.includes("/"))) return null;
  if (isMausNote(source)) return "note";
  const name = source.slice(source.lastIndexOf("/") + 1);
  const path = source.slice(source.indexOf("/") + 1);
  const local = path.startsWith("workspace/")
    ? path.slice("workspace/".length)
    : path;
  if (/^SOUL\.md$/iu.test(local)) return "soul";
  if (/^IDENTITY\.md$/iu.test(local)) return "identity";
  if (
    /^MEMORY\.md$/iu.test(name) &&
    (local === name || path === `memories/${name}`)
  )
    return "memory";
  if (
    DAILY_NOTE.test(name) &&
    (direct || local === `memory/${name}` || source === `memory/${name}`)
  )
    return "note";
  if (
    /^SKILL\.md$/iu.test(name) &&
    (local === name ||
      local.startsWith("skills/") ||
      source.startsWith("skills/"))
  ) {
    if (/\/(?:assets|examples|references|scripts)\//iu.test(source))
      return null;
    return "skill";
  }
  if (
    (direct && path === "manus.py") ||
    path === "app/prompt/manus.py" ||
    source === "app/prompt/manus.py" ||
    source === "prompt/manus.py"
  )
    return "manus";
  if (path === "state.db") return "database";
  if (path === "state.db-wal" || path === "state.db-journal") return "journal";
  if (!/\.jsonl?$/u.test(name) || NON_CHAT.test(name)) return null;
  if (direct || /^(?:history|conversations|messages)\.jsonl?$/u.test(path))
    return "history";
  if (path === `sessions/${name}` || source === `sessions/${name}`)
    return "history";
  if (/^(?:[^/]+\/)?agents\/[^/]+\/sessions\/[^/]+\.jsonl$/u.test(source))
    return "history";
  return null;
}

/** A manifest contains only paths relative to the explicitly granted folder. */
export function isBotImportPath(path: string, history: boolean): boolean {
  const kind = fileKind(`node/${path}`, false);
  if (kind === "history" || kind === "database") return history;
  return kind !== null && kind !== "journal";
}

interface Input {
  readonly file: File;
  readonly source: string;
  readonly kind: InputKind;
}

export type ImportFiles = readonly File[] & {
  readonly importRoot?: { readonly offset: number; readonly skipped: number };
};

/** Keep independent budgets so a bundle of installed skills can't crowd
 * out a profile or its conversations. Only metadata is inspected here. */
function previewFiles(files: ImportFiles, warnings: string[]) {
  const offset = files.importRoot?.offset ?? 0;
  const sourceOf = (file: File) =>
    offset
      ? file.webkitRelativePath.slice(offset)
      : file.webkitRelativePath || file.name;
  const inputs: Input[] = [];
  const skills: File[] = [];
  const journals = new Map<string, string>();
  let skipped = files.importRoot?.skipped ?? 0;
  let largeDocuments = 0;
  let largeHistories = 0;

  function budget(
    label: string,
    count: number,
    mib: number,
    hint = "Choose fewer files.",
  ) {
    let remaining = mib * MIB;
    let warned = false;
    return (file: File, source: string, kind: InputKind) => {
      if (count <= 0 || file.size > remaining) {
        if (!warned)
          warnings.push(
            `Skipped files beyond the ${label} preview limit. ${hint}`,
          );
        warned = true;
        return;
      }
      count--;
      remaining -= file.size;
      inputs.push({ file, source, kind });
    };
  }

  const documents = budget("512 document / 8 MiB", 512, 8);
  const notes = budget("512 daily note / 32 MiB", 512, 32);
  const history = budget("512 history file / 64 MiB", 512, 64);
  const database = budget("one state.db / 64 MiB", 1, 64, LARGE_HERMES_HINT);
  for (const file of files) {
    const source = sourceOf(file);
    const kind = fileKind(source, !file.webkitRelativePath);
    if (kind === null) {
      skipped++;
    } else if (kind === "journal") {
      if (file.size)
        journals.set(source.slice(0, source.lastIndexOf("-")), file.name);
    } else if (kind === "database") {
      database(file, source, kind);
    } else if (kind === "history") {
      if (file.size > 10 * MIB) largeHistories++;
      else history(file, source, kind);
    } else if (file.size > 128 * 1024) {
      largeDocuments++;
    } else if (kind === "skill") {
      skills.push(file);
    } else if (kind === "note") {
      notes(file, source, kind);
    } else {
      documents(file, source, kind);
    }
  }
  for (const file of skills) documents(file, sourceOf(file), "skill");
  if (largeHistories)
    warnings.push(
      `Skipped history files over 10 MiB: ${String(largeHistories)}.`,
    );
  if (largeDocuments)
    warnings.push(`Skipped documents over 128 KiB: ${String(largeDocuments)}.`);
  if (!inputs.length && !warnings.length) {
    warnings.push(
      "No matching files. Choose an agent folder, SOUL.md, IDENTITY.md, MEMORY.md, a daily note, SKILL.md, manus.py, state.db or a JSON or JSONL conversation.",
    );
  } else if (skipped > 0) {
    warnings.push(
      `Skipped ${String(skipped)} other ${skipped === 1 ? "file" : "files"} outside the supported names and folders.`,
    );
  }
  return { inputs, journals };
}

/** Read common scalar forms only. Never resolve YAML tags, aliases or objects. */
function scalar(value: string): string | null {
  if (value.startsWith('"')) {
    const quoted = /^("(?:[^"\\]|\\.)*")(?:\s+#.*)?$/u.exec(value)?.[1];
    if (quoted === undefined) return null;
    try {
      const decoded: unknown = JSON.parse(quoted);
      return typeof decoded === "string" ? decoded : null;
    } catch {
      return null;
    }
  }
  if (value.startsWith("'")) {
    const match = /^'((?:[^']|'')*)'(?:\s+#.*)?$/u.exec(value);
    return match?.[1]?.replaceAll("''", "'") ?? null;
  }
  if (/^[!&*[{>|]/u.test(value)) return null;
  const comment = value.search(/\s#/u);
  return comment < 0 ? value : value.slice(0, comment);
}

function readSkill(text: string): ImportedSkill | null {
  const fields: { name?: string; description?: string } = {};
  const start = /^(?:[ \t]*\n)*---[ \t]*\n/u.exec(text);
  if (start !== null) {
    const fence = /^---[ \t]*(?:\n|$)/gmu;
    fence.lastIndex = start[0].length;
    const end = fence.exec(text);
    if (end === null) return null;
    const lines = text.slice(start[0].length, end.index).split("\n");
    text = text.slice(fence.lastIndex).replace(/^(?:[ \t]*\n)+/u, "");
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i] ?? "";
      // Indented metadata can contain its own name or description.
      if (!/^(?:name|description):/u.test(line)) continue;
      const key = line.startsWith("name:") ? "name" : "description";
      if (fields[key] !== undefined) return null;
      const raw = line.slice(key.length + 1).trim();
      const block = /^[>|][+-]?(?:\s+#.*)?$/u.test(raw);
      let value = block ? "" : scalar(raw);
      if (value === null) return null;
      while (i + 1 < lines.length) {
        const next = lines[i + 1] ?? "";
        if (next !== "" && !/^\s/u.test(next)) break;
        if (block || next.trim()) {
          value += (raw.startsWith("|") ? "\n" : " ") + next.trim();
        }
        i++;
      }
      if (value.includes("\0")) return null;
      if (value.trim()) fields[key] = value.trim();
    }
  }
  const title =
    fields.name ??
    /^#[ \t]+(\S.*)$/mu.exec(text)?.[1]?.trim() ??
    "Imported skill";
  return { title, summary: fields.description ?? title, content: text };
}

export async function readBotImport(
  files: ImportFiles,
): Promise<{ items: ImportItem[]; warnings: string[] }> {
  if (files.length > MAX_PATHS) {
    return {
      items: [],
      warnings: [
        "More than 100,000 files. Choose individual files or a smaller folder.",
      ],
    };
  }
  const items: ImportItem[] = [];
  const warnings: string[] = [];
  const { inputs, journals } = previewFiles(files, warnings);
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const seen = new Set<string>();
  const personalities = new Map<
    string,
    { kind: "identity" | "soul"; source: string; content: string }[]
  >();
  let otherAgent = false;
  let chats = 0;
  let messages = 0;
  let warnedAboutOverflow = false;

  function addChats(source: string, entries: readonly ImportedChat[]) {
    for (const chat of entries) {
      if (chats >= 1024 || messages + chat.messages.length > 100_000) {
        if (!warnedAboutOverflow) {
          warnings.push(
            "Skipped whole conversations beyond the preview limit of 1,024 chats or 100,000 messages. Choose fewer files.",
          );
          warnedAboutOverflow = true;
        }
        continue;
      }
      chats++;
      messages += chat.messages.length;
      items.push({ kind: "chat", source, ...chat });
    }
  }

  function add(item: Exclude<ImportItem, { kind: "chat" }>) {
    if (!item.content.trim()) {
      warnings.push(`${item.source}: skipped empty ${item.kind}.`);
      return;
    }
    items.push(item);
  }

  for (const { file, source, kind } of inputs) {
    if (kind === "database") {
      const journal = journals.get(source);
      if (journal) {
        warnings.push(
          `${source}: skipped. Manual imports can't safely read ${journal}. Use a consistent SQLite backup, an updated node or a detected bot in the updated desktop app.`,
        );
        continue;
      }
      if (!file.webkitRelativePath) {
        warnings.push(
          `${source}: a file picked alone may be missing changes from its journal. Use a consistent SQLite backup.`,
        );
      }
      const history = await readHermesHistory(file);
      for (const warning of history.warnings)
        warnings.push(`${source}: ${warning}`);
      addChats(source, history.chats);
      continue;
    }
    let text: string;
    try {
      text = decoder.decode(await file.arrayBuffer());
    } catch {
      warnings.push(`${source}: could not read as UTF-8 text.`);
      continue;
    }
    if (text.includes("\0")) {
      warnings.push(`${source}: skipped binary data.`);
      continue;
    }
    if (kind === "history") {
      const agent = /(?:^|\/)agents\/([^/]+)\/sessions\//u.exec(source)?.[1];
      if (agent !== undefined && agent !== "main") otherAgent = true;
      const history = readChatImport(text, source);
      for (const warning of history.warnings) warnings.push(warning);
      addChats(source, history.chats);
      continue;
    }
    text = text.replace(/\r\n?/gu, "\n");
    if (kind === "skill") {
      const skill = readSkill(text);
      if (skill === null) {
        warnings.push(`${source}: invalid or unsupported skill front matter.`);
      } else {
        add({ kind, source, ...skill });
      }
    } else if (kind === "manus") {
      const prompts = readManusPrompts(text);
      if (prompts === null) {
        warnings.push(
          `${source}: expected only literal SYSTEM_PROMPT or NEXT_STEP_PROMPT assignments.`,
        );
        continue;
      }
      if (prompts.system !== undefined) {
        add({ kind: "soul", source, content: prompts.system });
      }
      if (prompts.next !== undefined) {
        add({
          kind: "skill",
          source,
          title: "OpenManus next step",
          summary: "How to choose and explain the next step.",
          content: prompts.next,
        });
      }
    } else if (kind === "note") {
      add({ kind, source, title: file.name.slice(0, -3), content: text });
    } else if (kind === "memory") {
      add({ kind, source, content: text });
    } else if (!text.trim()) {
      warnings.push(`${source}: skipped empty ${kind}.`);
    } else {
      const folder = source.slice(0, source.lastIndexOf("/") + 1);
      const group = personalities.get(folder) ?? [];
      group.push({ kind, source, content: text });
      personalities.set(folder, group);
    }
  }
  // Join only unambiguous siblings, never two personalities or two agents.
  const souls: ImportItem[] = [];
  for (const group of personalities.values()) {
    const identity = group.find((entry) => entry.kind === "identity");
    const soul = group.find((entry) => entry.kind === "soul");
    if (group.length === 2 && identity && soul) {
      souls.push({
        kind: "soul",
        source: `${identity.source} + ${soul.source}`,
        content: `${identity.content}\n\n${soul.content}`,
      });
    } else {
      for (const { source, content } of group)
        souls.push({ kind: "soul", source, content });
    }
  }
  items.unshift(...souls);
  for (const item of items) {
    if (item.kind === "chat" || item.kind === "note") continue;
    const key = item.kind === "skill" ? `skill:${item.title}` : item.kind;
    if (seen.has(key)) {
      const reason =
        item.kind === "skill"
          ? "Duplicate skill title. Rename one or select only one."
          : `Duplicate ${item.kind.toUpperCase()}. Select only one.`;
      warnings.push(`${item.source}: ${reason}`);
    }
    seen.add(key);
  }
  if (otherAgent) {
    warnings.push(
      "Check the OpenClaw agent in each chat's source path. Select only conversations for this bot.",
    );
  }
  return { items, warnings };
}
