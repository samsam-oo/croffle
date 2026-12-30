import { describe, expect, it } from "vitest";

import { readChatImport } from "./chatImport";
import { warningText } from "./importWarning";

const png =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const image = { type: "image", mimeType: "image/png", data: png };
const imported = { mime: "image/png", data: png };

function lines(...records: unknown[]) {
  return records.map((record) => JSON.stringify(record)).join("\r\n");
}

describe("readChatImport", () => {
  it("reads the OpenClaw transcript in order, with its last session name and original timestamps", () => {
    const source = ".openclaw/agents/main/sessions/old.jsonl";
    const text = lines(
      {
        type: "session",
        version: 3,
        id: "abc",
        cwd: "/private",
        name: "First",
      },
      { type: "session_info", name: "Renamed" },
      {
        type: "message",
        id: "a",
        parentId: null,
        timestamp: "2025-01-01T00:00:00Z",
        message: {
          role: "user",
          content: [{ type: "text", text: "  첫 줄\r\n둘째 줄  " }, image],
          timestamp: 1735689600123,
        },
      },
      {
        type: "message",
        id: "b",
        parentId: "a",
        timestamp: "2024-01-01T01:00:00.123+01:00",
        message: {
          role: "assistant",
          content: [
            { type: "text", text: " A " },
            { type: "thinking", text: "private" },
            { type: "toolCall", text: "private" },
            { type: "text", text: "B\n" },
          ],
        },
      },
      {
        type: "message",
        role: "tool",
        message: { role: "assistant", content: "private" },
      },
      {
        type: "message",
        message: {
          role: "toolResult",
          content: [image, { type: "text", text: "private" }],
        },
      },
      {
        type: "message",
        message: { role: "user", display: false, content: "private" },
      },
      { type: "message", message: { role: "assistant", content: "NO_REPLY" } },
      {
        type: "custom_message",
        message: { role: "assistant", content: "private" },
      },
      { type: "compaction", summary: "private" },
      { type: "session_info", name: " 최종 제목 " },
    );
    const { chats, warnings } = readChatImport(text, source);
    expect(chats).toEqual([
      {
        title: "최종 제목",
        messages: [
          {
            role: "user",
            text: "  첫 줄\r\n둘째 줄  ",
            created_at_ms: 1735689600123,
            images: [imported],
          },
          { role: "assistant", text: " A \nB\n", created_at_ms: 1704067200123 },
        ],
      },
    ]);
    expect(warnings.map(warningText).join(" ")).toContain(source);
    expect(warnings.map(warningText).join(" ")).not.toContain("private");
  });

  it("keeps the edited OpenClaw message, not older versions, internal inputs or hidden sessions", () => {
    const { chats, warnings } = readChatImport(
      lines(
        { type: "session", id: "one", title: "Before" },
        {
          type: "message",
          id: "first",
          message: { role: "user", content: "Removed" },
        },
        {
          type: "message",
          id: "second",
          supersedesEntryId: "first",
          message: { role: "user", content: "Revised" },
        },
        {
          type: "message",
          id: "third",
          message: {
            role: "user",
            content: "Private",
            provenance: { kind: "internal_system" },
          },
        },
        { type: "session", id: "two", hidden: true },
        { type: "message", message: { role: "user", content: "Private" } },
        { type: "session", id: "three", title: "After" },
        {
          type: "message",
          message: { role: "assistant", content: "New reply" },
        },
      ),
      "history.jsonl",
    );
    expect(chats).toEqual([
      {
        title: "Before",
        messages: [{ role: "user", text: "Revised", created_at_ms: 0 }],
      },
      {
        title: "After",
        messages: [{ role: "assistant", text: "New reply", created_at_ms: 0 }],
      },
    ]);
    expect(warnings.map(warningText).join(" ")).toMatch(/replaced/u);
  });

  it("keeps Hermes exported sessions separate, including compacted but not undone turns or model context", () => {
    const { chats, warnings } = readChatImport(
      lines(
        {
          id: "1",
          title: "Research",
          system_prompt: "private",
          messages: [
            { role: "system", content: "private" },
            {
              role: "user",
              content: "One",
              timestamp: 1700000000.125,
              active: 0,
              compacted: 1,
              api_content: "private",
            },
            {
              role: "assistant",
              content:
                "<REASONING_SCRATCHPAD>private</REASONING_SCRATCHPAD>Two",
              timestamp: 1700000001,
              active: 0,
              compacted: 1,
              reasoning_content: "private",
            },
            { role: "user", content: "private", _compressed_summary: true },
            {
              role: "user",
              content: "private",
              display_metadata: { model_only: true },
            },
            { role: "assistant", content: "private", display_kind: "thinking" },
            { role: "user", content: "private", active: 0, compacted: 0 },
            {
              role: "assistant",
              content: "Three<tool_call>private</tool_call>!",
              active: 1,
              tool_calls: [{ arguments: "private" }],
            },
          ],
        },
        {
          session_id: "2",
          messages: [
            { role: "user", content: "Next" },
            { role: "assistant", content: "<think>private" },
          ],
        },
        {
          session_id: "3",
          source: "subagent",
          messages: [{ role: "user", content: "private" }],
        },
      ),
      "export.jsonl",
    );
    expect(chats).toEqual([
      {
        title: "Research",
        messages: [
          { role: "user", text: "One", created_at_ms: 1700000000125 },
          { role: "assistant", text: "Two", created_at_ms: 1700000001000 },
          { role: "assistant", text: "Three!", created_at_ms: 0 },
        ],
      },
      {
        title: "Next",
        messages: [{ role: "user", text: "Next", created_at_ms: 0 }],
      },
    ]);
    expect(warnings.map(warningText).join(" ")).toMatch(/skipped/iu);
  });

  it("groups interleaved prompt exports by session and recovers good JSONL records around damage", () => {
    const first = lines({
      session_id: "b",
      role: "user",
      text: "First",
      created_at: "2024-01-01T00:00:00Z",
    });
    const last = lines(
      { session_id: "a", role: "user", text: "Other", created_at_ms: 350 },
      {
        session_id: "b",
        role: "assistant",
        content: "Last",
        timestamp: "1700000000123",
      },
    );
    const { chats, warnings } = readChatImport(
      `\uFEFF${first}\n{"broken\n\n${last}`,
      "sessions/history.jsonl",
    );
    expect(chats).toEqual([
      {
        title: "First",
        messages: [
          { role: "user", text: "First", created_at_ms: 1704067200000 },
          { role: "assistant", text: "Last", created_at_ms: 1700000000123 },
        ],
      },
      {
        title: "Other",
        messages: [{ role: "user", text: "Other", created_at_ms: 350 }],
      },
    ]);
    expect(warnings.map(warningText).join(" ")).toMatch(/malformed JSON/u);
  });

  it("reads saved OpenManus memory, not the prompts, tools, or base64 from tool output", () => {
    const { chats, warnings } = readChatImport(
      JSON.stringify(
        {
          title: "Saved",
          system_prompt: "private",
          memory: {
            max_messages: 100,
            messages: [
              { role: "user", content: null, base64_image: png },
              {
                role: "assistant",
                content: "Inspecting",
                tool_calls: [
                  { type: "function", function: { arguments: "private" } },
                ],
              },
              { role: "tool", content: "private", base64_image: png },
              { role: "assistant", content: "Done" },
            ],
          },
        },
        null,
        2,
      ),
      "messages.json",
    );
    expect(chats).toEqual([
      {
        title: "Saved",
        messages: [
          { role: "user", text: "", images: [imported], created_at_ms: 0 },
          { role: "assistant", text: "Inspecting", created_at_ms: 0 },
          { role: "assistant", text: "Done", created_at_ms: 0 },
        ],
      },
    ]);
    expect(warnings.map(warningText).join(" ")).toMatch(/tool/iu);
  });

  it("accepts inline data URLs and rejects external references, unsupported, mismatched, hidden and malformed images", () => {
    const content = [
      { type: "image_url", image_url: { url: `data:image/png;base64,${png}` } },
      {
        type: "image_url",
        image_url: { url: "https://example.org/not-loaded.png" },
      },
      {
        type: "image_url",
        image_url: { url: `data:image/svg+xml;base64,${png}` },
      },
      { ...image, mimeType: "image/jpeg" },
      { ...image, hidden: true },
      { ...image, data: `${png}====` },
      {
        type: "image",
        source: { type: "base64", media_type: "image/png", data: png },
      },
      { type: "output_text", text: "Caption" },
    ];
    const { chats, warnings } = readChatImport(
      JSON.stringify([{ role: "assistant", content }]),
      "history.json",
    );
    expect(chats[0]?.messages).toEqual([
      {
        role: "assistant",
        text: "Caption",
        images: [imported, imported],
        created_at_ms: 0,
      },
    ]);
    expect(warnings.map(warningText).join(" ")).toMatch(/media/iu);
  });

  it("warns rather than silently losing surplus images or changing a caption", () => {
    const content = [
      ...Array.from({ length: 7 }, () => image),
      { type: "text", text: "Caption" },
    ];
    const { chats, warnings } = readChatImport(
      JSON.stringify([{ role: "user", content }]),
      "history.json",
    );
    expect(chats[0]?.messages[0]).toMatchObject({
      text: "Caption",
      images: Array.from({ length: 6 }, () => imported),
    });
    expect(warnings.map(warningText).join(" ")).toMatch(/6 per message/u);
  });

  it("limits Unicode titles without shortening valid long text, including literal tags typed by a user", () => {
    const content = `  <think>literal</think>\n${"가".repeat(65536)}\n `;
    const title = "𐐀".repeat(80);
    const { chats, warnings } = readChatImport(
      JSON.stringify({
        conversations: [
          { title: ` ${title}more`, history: [{ role: "user", content }] },
          { title: "\0", messages: [{ role: "assistant", text: "Hello" }] },
        ],
      }),
      "conversations.json",
    );
    expect(chats).toEqual([
      { title, messages: [{ role: "user", text: content, created_at_ms: 0 }] },
      {
        title: "Imported chat",
        messages: [{ role: "assistant", text: "Hello", created_at_ms: 0 }],
      },
    ]);
    expect(warnings).toEqual([]);
  });

  it("skips invalid and oversized Unicode messages whole, keeps valid text undated for malformed dates", () => {
    const messages = [
      null,
      { role: "user", content: "\ud800" },
      { role: "user", content: "\0" },
      { role: "user", content: " \n" },
      { role: "assistant", content: "가".repeat(349526) },
      { role: "user", content: { text: "private" } },
      { role: ["assistant"], content: "private" },
      { role: "user", content: "Valid", created_at: "2024-02-30" },
      { role: "assistant", content: "OK", timestamp: [1700000000000] },
    ];
    const { chats, warnings } = readChatImport(
      JSON.stringify({ sessions: [{ messages }] }),
      "backup.json",
    );
    expect(chats).toEqual([
      {
        title: "Valid",
        messages: [
          { role: "user", text: "Valid", created_at_ms: 0 },
          { role: "assistant", text: "OK", created_at_ms: 0 },
        ],
      },
    ]);
    expect(warnings.map(warningText).join(" ")).toMatch(/1 MiB/u);
    expect(warnings.map(warningText).join(" ")).toMatch(/invalid dates/u);
  });

  it.each([
    "",
    "not JSON",
    '{"messages": [',
    "{}",
    "[null]",
    '{"tools":[{"role":"user","content":"private"}]}',
  ])("reports an unreadable history (%#)", (text) => {
    const { chats, warnings } = readChatImport(text, "history.json");
    expect(chats).toEqual([]);
    expect(warnings.map(warningText).join(" ")).toContain("history.json:");
  });
});
