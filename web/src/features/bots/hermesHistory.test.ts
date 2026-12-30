// @vitest-environment node
import initSqlJs, { type Database } from "sql.js/dist/sql-asm.js";
import { describe, expect, it } from "vitest";

import { t } from "../../i18n";
import { readHermesSnapshot } from "./hermesDatabase";
import { readHermesHistory } from "./hermesHistory";

async function snapshot(
  populate: (db: Database) => void,
  wal = false,
): Promise<File> {
  const SQL = await initSqlJs({ useOldExtensionFunctions: false });
  const db = new SQL.Database();
  try {
    populate(db);
    const bytes = db.export().slice();
    // A checkpoint with the WAL read/write versions, without a sidecar.
    if (wal) bytes[18] = bytes[19] = 2;
    return new File([bytes], "state.db");
  } finally {
    db.close();
  }
}

const png =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

describe("Hermes SQLite history", () => {
  it("keeps separate titles, display order, original dates and only visible content", async () => {
    const file = await snapshot((db) => {
      db.run(`
        CREATE TABLE sessions(id TEXT PRIMARY KEY, title TEXT, source TEXT, hidden INTEGER DEFAULT 0);
        INSERT INTO sessions(id, title, source) VALUES ('a', 'Seoul', 'cli'), ('b', 'Notes', 'telegram'), ('c', 'Private', 'tool');
        CREATE TABLE messages(
          id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, timestamp REAL,
          active INTEGER DEFAULT 1, compacted INTEGER DEFAULT 0, display_order INTEGER,
          display_kind TEXT, display_metadata TEXT, _compressed_summary INTEGER DEFAULT 0,
          reasoning TEXT, tool_calls TEXT, api_content TEXT
        );
        INSERT INTO messages(id, session_id, role, content, timestamp, active, compacted, display_order) VALUES
          (1, 'a', 'user', '  안녕\n', 1730000002.125, 0, 1, 1),
          (2, 'a', 'assistant', 'old copy', 1730000001, 0, 1, 2),
          (3, 'a', 'user', 'rewound', 1730000003, 0, 0, 3),
          (4, 'a', 'user', '[{"type":"text","text":"literal JSON"}]', 1730000004, 1, 0, 4),
          (5, 'a', 'assistant', '안녕하세요!', 1730000001, 1, 0, 2);
        UPDATE messages SET reasoning = 'private', tool_calls = 'private', api_content = 'private' WHERE id = 5;
        INSERT INTO messages(session_id, role, content) VALUES
          ('a', 'system', 'system prompt'), ('a', 'tool', 'tool output'), ('c', 'user', 'internal task');
        INSERT INTO messages(session_id, role, content, display_kind, display_metadata, _compressed_summary) VALUES
          ('a', 'user', 'private', 'hidden', NULL, 0),
          ('a', 'user', 'private', NULL, '{"model_only":true}', 0),
          ('a', 'assistant', 'private', NULL, NULL, 1);
      `);
      // SQLite TEXT can contain embedded NULs; a bound JS string can't
      // represent the Hermes marker through sql.js's C string interface.
      const parts = [
        { type: "thinking", thinking: "private" },
        {
          type: "image_url",
          image_url: { url: `data:image/png;base64,${png}` },
        },
        { type: "tool_result", content: "private" },
      ];
      db.run(
        "INSERT INTO messages(session_id, role, content, timestamp) VALUES ('b', 'user', CAST(? AS TEXT), 1730000005.75)",
        [new TextEncoder().encode(`\0json:${JSON.stringify(parts)}`)],
      );
    });
    const { chats, warnings } = await readHermesSnapshot(file);
    expect(chats).toEqual([
      {
        title: "Notes",
        messages: [
          {
            role: "user",
            text: "",
            images: [{ mime: "image/png", data: png }],
            created_at_ms: 1730000005750,
          },
        ],
      },
      {
        title: "Seoul",
        messages: [
          { role: "user", text: "  안녕\n", created_at_ms: 1730000002125 },
          {
            role: "assistant",
            text: "안녕하세요!",
            created_at_ms: 1730000001000,
          },
          {
            role: "user",
            text: '[{"type":"text","text":"literal JSON"}]',
            created_at_ms: 1730000004000,
          },
        ],
      },
    ]);
    expect(warnings.map((key) => t(key)).join(" ")).toMatch(/skipped/iu);
    expect(warnings.map((key) => t(key)).join(" ")).not.toContain("private");
  });

  it.each([
    { marker: "", truncated: false },
    {
      marker: "CREATE TABLE croffle_preview_truncated(unused TEXT)",
      truncated: true,
    },
    {
      marker: "CREATE VIEW croffle_preview_truncated AS SELECT * FROM missing",
      truncated: false,
    },
  ])("warns only for a marked preview (#$#)", async ({ marker, truncated }) => {
    const file = await snapshot((db) => {
      db.run(`
        CREATE TABLE sessions(id TEXT PRIMARY KEY);
        INSERT INTO sessions VALUES ('s');
        CREATE TABLE messages(session_id TEXT, role TEXT, content TEXT, timestamp REAL);
        INSERT INTO messages VALUES ('s', 'user', 'Kept', 1730000002);
        ${marker}
      `);
    });
    const { chats, warnings } = await readHermesSnapshot(file);
    expect(chats[0]?.messages[0]?.text).toBe("Kept");
    expect(
      warnings.some((warning) => t(warning).includes("Not all Hermes chats")),
    ).toBe(truncated);
  });

  it("reads the checkpoint of a WAL database and warns about possibly missing messages", async () => {
    const file = await snapshot((db) => {
      db.run(`
        CREATE TABLE sessions(id TEXT PRIMARY KEY);
        INSERT INTO sessions VALUES ('s');
        CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, timestamp REAL);
        INSERT INTO messages VALUES (1, 's', 'user', 'Day trip', NULL);
      `);
    }, true);
    const { chats, warnings } = await readHermesSnapshot(file);
    expect(chats).toEqual([
      {
        title: "Day trip",
        messages: [{ role: "user", text: "Day trip", created_at_ms: 0 }],
      },
    ]);
    expect(warnings.map((key) => t(key)).join(" ")).toMatch(
      /checkpointed.*SQLite backup/u,
    );
  });

  it("warns instead of importing partial or malformed messages", async () => {
    const file = await snapshot((db) => {
      db.run(`
        CREATE TABLE sessions(id TEXT PRIMARY KEY, title TEXT);
        INSERT INTO sessions VALUES ('s', 'Travel');
        CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, timestamp REAL);
        INSERT INTO messages VALUES (1, 's', 'user', 'kept', 1730000002),
          (2, 's', 'assistant', char(0) || 'json:[', 1730000003),
          (3, 's', 'assistant', 'first' || char(0) || 'rest', 1730000004);
      `);
      db.run("INSERT INTO messages VALUES (4, 's', 'user', ?, 1730000005)", [
        "x".repeat(1024 * 1024 + 1),
      ]);
    });
    const { chats, warnings } = await readHermesSnapshot(file);
    expect(chats).toEqual([
      {
        title: "Travel",
        messages: [
          { role: "user", text: "kept", created_at_ms: 1730000002000 },
        ],
      },
    ]);
    expect(warnings.map((key) => t(key)).join(" ")).toMatch(/malformed/iu);
    expect(warnings.map((key) => t(key)).join(" ")).toMatch(/1 MiB/iu);
  });

  it("rejects views, generated columns and non-databases without disclosing their contents", async () => {
    for (const schema of [
      `CREATE VIEW messages AS SELECT 1 AS id, 's' AS session_id, 'user' AS role, 'private' AS content`,
      `CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT GENERATED ALWAYS AS ('private'));
       INSERT INTO messages(id, session_id, role) VALUES (1, 's', 'user')`,
    ]) {
      const file = await snapshot((db) => {
        db.run(
          "CREATE TABLE sessions(id TEXT PRIMARY KEY); INSERT INTO sessions VALUES ('s');",
        );
        db.run(schema);
      });
      const { chats, warnings } = await readHermesSnapshot(file);
      expect(chats).toEqual([]);
      expect(warnings.map((key) => t(key)).join(" ")).toMatch(
        /could not read/iu,
      );
      expect(warnings.map((key) => t(key)).join(" ")).not.toContain("private");
    }
    const invalid = await readHermesSnapshot(
      new File(["not SQLite"], "state.db"),
    );
    expect(invalid.chats).toEqual([]);
    expect(invalid.warnings.map((key) => t(key)).join(" ")).toMatch(
      /could not read/iu,
    );
  });

  it("declines an oversized file before trying to start the reader", async () => {
    const block = new Blob([new Uint8Array(1024 * 1024)]);
    const file = new File([...Array<Blob>(64).fill(block), "x"], "state.db");
    const { chats, warnings } = await readHermesHistory(file);
    expect(chats).toEqual([]);
    expect(warnings.map((key) => t(key)).join(" ")).toMatch(/64 MiB/u);
  });
});
