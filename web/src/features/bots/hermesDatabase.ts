import initSqlJs, { type Database } from "sql.js/dist/sql-asm.js";
import { MAX_TIME_MS } from "../connection/protocol";
import type { ImportedMessage } from "./botImport";
import { readChatContent, readChatTitle } from "./chatImport";
import type { HermesHistory } from "./hermesHistory";

// Hermes encodes multimodal content as a NUL-prefixed JSON string. sql.js
// stops TEXT at the first NUL, so read the bytes instead. Ordinary JSON-looking
// messages are literal text, not structured content.
const JSON_PREFIX = "\0json:";
const MAX_SERIALIZED_BYTES = 12 * 1024 * 1024;
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function decodeContent(bytes: Uint8Array): unknown {
  const text = decoder.decode(bytes);
  if (!text.startsWith(JSON_PREFIX)) return text;
  const value: unknown = JSON.parse(text.slice(JSON_PREFIX.length));
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? [value]
    : value;
}

function columns(db: Database, table: "messages" | "sessions"): Set<string> {
  const rows = db.exec(`PRAGMA table_xinfo(${table})`)[0]?.values;
  if (!rows) throw new Error("Missing table");
  const names = new Set<string>();
  for (const [, name, , , , , hidden] of rows) {
    // Generated columns can evaluate expressions supplied by the database.
    if (hidden !== 0 || typeof name !== "string")
      throw new Error("Unsupported column");
    names.add(name);
  }
  return names;
}

// Choose only fixed projections for the columns that existed in that Hermes
// version. Never use names or SQL from the file to build a query.
function messageQuery(fields: Set<string>): string {
  const id = fields.has("id") ? "id" : "rowid";
  const slot = fields.has("display_order")
    ? `coalesce(display_order, ${id})`
    : id;
  const active = fields.has("active") ? "active" : "1";
  const compacted = fields.has("compacted") ? "compacted" : "0";
  const time = fields.has("timestamp") ? "timestamp" : "NULL";
  const visible = [
    "role IN ('user', 'assistant')",
    `(${active} = 1 OR ${compacted} = 1)`,
    "typeof(content) = 'text'",
  ];
  if (fields.has("_compressed_summary"))
    visible.push("_compressed_summary = 0");
  if (fields.has("compressed_summary")) visible.push("compressed_summary = 0");
  if (fields.has("display_kind")) {
    visible.push(
      "coalesce(display_kind, '') NOT IN ('hidden', 'reasoning', 'analysis', 'thinking', 'tool_call', 'tool_result')",
    );
  }
  if (fields.has("display_metadata")) {
    visible.push(`CASE WHEN display_metadata IS NULL THEN 1
      WHEN json_valid(display_metadata) THEN coalesce(json_extract(display_metadata, '$.model_only'), 0) = 0
      ELSE 0 END`);
  }
  // Read large payloads only for visible messages, with room for JSON escaping
  // and media alongside text. The decoded text has its own 1 MiB limit.
  return `SELECT CASE WHEN typeof(session_id) = 'text' AND instr(session_id, char(0)) = 0
        THEN session_id END, ${slot}, ${active}, role, ${time},
      CASE WHEN ${visible.join(" AND ")} THEN
        CASE WHEN octet_length(content) > ${String(MAX_SERIALIZED_BYTES)} THEN -1 ELSE CAST(content AS BLOB) END
      END
    FROM messages NOT INDEXED ORDER BY ${id} DESC`;
}

interface DisplayRow {
  active: boolean;
  message: ImportedMessage;
}

function history(db: Database, warnings: Set<string>): HermesHistory {
  db.run(
    "PRAGMA trusted_schema = OFF; PRAGMA query_only = ON; PRAGMA cache_size = -512",
  );
  // Do not query views or virtual tables masquerading as transcripts.
  const tables = db.exec(`SELECT name FROM sqlite_schema WHERE type = 'table'
    AND rootpage > 0 AND name IN ('messages', 'sessions')`)[0]?.values;
  if (tables?.length !== 2) throw new Error("Missing Hermes tables");
  // The marker is untrusted. Inspect only its name, never its contents.
  if (
    db.exec(`SELECT 1 FROM sqlite_schema WHERE type = 'table'
      AND name = 'croffle_preview_truncated' LIMIT 1`).length
  ) {
    warnings.add(
      "Not all Hermes chats are included in this preview. Export missing chats separately.",
    );
  }
  const sessionFields = columns(db, "sessions");
  const messages = db.prepare(messageQuery(columns(db, "messages")));
  const sessions = new Map<string, Map<number, DisplayRow>>();
  const warn = (reason: string) => {
    warnings.add(reason);
  };
  let count = 0;
  while (messages.step()) {
    const [session, slot, active, role, timestamp, content] = messages.get();
    if (content === -1) {
      warn(
        "Skipped message data over 12 MiB including media. Export the chat separately.",
      );
      continue;
    }
    if (
      !(content instanceof Uint8Array) ||
      (role !== "user" && role !== "assistant")
    ) {
      warn("Skipped hidden, superseded, system, tool or non-text messages.");
      continue;
    }
    if (
      typeof session !== "string" ||
      !session ||
      typeof slot !== "number" ||
      !Number.isSafeInteger(slot)
    ) {
      warn("Skipped messages without a valid session or position.");
      continue;
    }
    const rows = sessions.get(session);
    if (!rows && sessions.size >= 512) {
      warn("Only the 512 most recently written chats are shown.");
      continue;
    }
    // Compaction may leave multiple copies in a display slot. Prefer the
    // live one, then the newest by insertion id, never by wall-clock time.
    const existing = rows?.get(slot);
    if (existing && (existing.active || active !== 1)) continue;
    let value: unknown;
    try {
      value = decodeContent(content);
    } catch {
      warn("Skipped malformed Hermes message data.");
      continue;
    }
    const parsed = readChatContent(value, role, warn);
    if (parsed === null) continue;
    const ms = typeof timestamp === "number" ? Math.round(timestamp * 1000) : 0;
    const dated = ms > 0 && ms <= Number(MAX_TIME_MS);
    if (!dated) warn("Messages with missing or invalid dates are undated.");
    const row: DisplayRow = {
      active: active === 1,
      message: { role, ...parsed, created_at_ms: dated ? ms : 0 },
    };
    if (!existing && ++count > 50_000) {
      warn("More than 50,000 messages. Export fewer chats instead.");
      return { chats: [], warnings: [...warnings] };
    }
    if (rows) rows.set(slot, row);
    else sessions.set(session, new Map([[slot, row]]));
  }
  messages.free();

  const title = sessionFields.has("title") ? "title" : "NULL";
  const filters = ["id = ?"];
  if (sessionFields.has("hidden")) filters.push("hidden = 0");
  if (sessionFields.has("source"))
    filters.push("coalesce(source, '') NOT IN ('tool', 'subagent')");
  if (sessionFields.has("created_source"))
    filters.push("created_source IS NOT 'subagent'");
  const lookup = db.prepare(
    `SELECT ${title} FROM sessions WHERE ${filters.join(" AND ")} LIMIT 1`,
  );
  const chats: HermesHistory["chats"] = [];
  for (const [id, rows] of sessions) {
    lookup.bind([id]);
    if (!lookup.step()) {
      warn("Skipped hidden, tool or missing sessions.");
      continue;
    }
    const transcript = [...rows]
      .sort(([a], [b]) => a - b)
      .map(([, row]) => row.message);
    chats.push({
      title: readChatTitle(lookup.get()[0], transcript),
      messages: transcript,
    });
  }
  if (!chats.length) warn("No readable Hermes chats found.");
  return { chats, warnings: [...warnings] };
}

export async function readHermesSnapshot(file: File): Promise<HermesHistory> {
  const warnings = new Set<string>();
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (bytes[18] === 2 && bytes[19] === 2) {
      // Open the checkpoint alone in rollback mode. This array is private to
      // the worker; the original file and its journal are never modified.
      bytes[18] = bytes[19] = 1;
      warnings.add(
        "Only checkpointed data is shown. If recent messages are missing, use a consistent SQLite backup or preview the bot on an updated node or desktop app.",
      );
    }
    const SQL = await initSqlJs({ useOldExtensionFunctions: false });
    const db = new SQL.Database(bytes);
    try {
      return history(db, warnings);
    } finally {
      db.close();
    }
  } catch {
    // SQLite errors can quote data or schema text from an untrusted file.
    warnings.add(
      "Could not read this Hermes database. Choose an intact state.db from a consistent SQLite backup.",
    );
    return { chats: [], warnings: [...warnings] };
  }
}
