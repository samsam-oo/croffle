import { readManusPrompts } from "./openManus";

interface ImportedSkill {
  readonly title: string;
  readonly summary: string;
  readonly content: string;
}

/** Only reviewed text goes to the engine; source paths stay in the preview. */
export interface BotImport {
  readonly soul?: string;
  readonly memory?: string;
  readonly skills?: readonly ImportedSkill[];
}

export type ImportItem =
  | { kind: "soul" | "memory"; source: string; content: string }
  | {
      kind: "skill";
      source: string;
      title: string;
      summary: string;
      content: string;
    };

// The local preview can be larger than the final selection: Hermes installs
// bundled skills, and the user can shorten a long item before importing it.
const MAX_PATHS = 100_000;
const MAX_FILES = 512;
const MAX_FILE_BYTES = 128 * 1024;
const MAX_TOTAL_BYTES = 8 * 1024 * 1024;

/** The folder picker includes the selected directory itself in every path. */
function fileKind(source: string) {
  // Never search recursively for a profile. In particular, a Hermes home
  // may also contain profiles/<other>/ and backups with identical names.
  if (/\\|\p{Cc}|\/\.|^\.{1,2}\//u.test(source)) return null;
  if (/^(?:[^/]+\/)?SOUL\.md$/iu.test(source)) return "soul";
  if (/^(?:[^/]+\/)?(?:memories\/)?MEMORY\.md$/iu.test(source)) return "memory";
  if (/^(?:[^/]+\/)?(?:skills\/(?:[^/]+\/)*)?SKILL\.md$/iu.test(source)) {
    // A bundled example inside another skill is not an installed skill.
    if (/\/(?:assets|examples|references|scripts)\//iu.test(source))
      return null;
    return "skill";
  }
  if (/^(?:(?:(?:[^/]+\/)?app\/)?prompt\/)?manus\.py$/iu.test(source)) {
    return "manus";
  }
  return null;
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
  files: readonly File[],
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
  const seen = new Set<string>();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let matched = 0;
  let bytes = 0;
  let skipped = 0;

  function add(item: ImportItem) {
    if (!item.content.trim()) {
      warnings.push(`${item.source}: skipped empty ${item.kind}.`);
      return;
    }
    const key = item.kind === "skill" ? `skill:${item.title}` : item.kind;
    if (seen.has(key)) {
      const reason =
        item.kind === "skill"
          ? "Duplicate skill title. Rename one or select only one."
          : `Duplicate ${item.kind.toUpperCase()}. Select only one.`;
      warnings.push(`${item.source}: ${reason}`);
    }
    seen.add(key);
    items.push(item);
  }

  for (const file of files) {
    const source = file.webkitRelativePath || file.name;
    const kind = fileKind(source);
    if (kind === null) {
      skipped++;
      continue;
    }
    if (++matched > MAX_FILES) {
      warnings.push("Stopped after 512 matching files. Choose fewer files.");
      break;
    }
    if (file.size > MAX_FILE_BYTES) {
      warnings.push(`${source}: skipped file over 128 KiB.`);
      continue;
    }
    if (bytes + file.size > MAX_TOTAL_BYTES) {
      warnings.push("Stopped at the 8 MiB preview limit. Choose fewer files.");
      break;
    }
    bytes += file.size;
    let text: string;
    try {
      text = decoder.decode(await file.arrayBuffer()).replace(/\r\n?/gu, "\n");
    } catch {
      warnings.push(`${source}: could not read as UTF-8 text.`);
      continue;
    }
    if (text.includes("\0")) {
      warnings.push(`${source}: skipped binary data.`);
    } else if (kind === "skill") {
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
    } else {
      add({ kind, source, content: text });
    }
  }
  if (matched === 0) {
    warnings.push(
      "No matching files. Choose SOUL.md, MEMORY.md, SKILL.md, manus.py or the agent folder.",
    );
  } else if (skipped > 0) {
    warnings.push(
      `Skipped ${String(skipped)} other ${skipped === 1 ? "file" : "files"} outside the supported names and folders.`,
    );
  }
  return { items, warnings };
}
