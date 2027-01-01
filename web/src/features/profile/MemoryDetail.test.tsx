import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { BrowseProps, Doc } from "./api";
import { MemoryDetail } from "./MemoryDetail";

const now = "2026-12-26T10:00:00.000Z";
const note: Doc = {
  id: 7,
  title: "Lunch",
  summary: "",
  content: "Lunch is at noon.",
  created_at: now,
  updated_at: now,
  version: 11,
  status: "active",
  tags: [],
  role: null,
  links: [],
  backlinks: [],
  related: [],
  skill: false,
};
const shared: Doc = { ...note, id: 8, title: "USER", role: "user" };
const bot = { id: 2, name: "Scout", sessionId: 3n };

interface Action {
  op: string;
  version?: number;
  content?: string;
  offset?: number;
  limit?: number;
}

function reply(value: unknown, status = 200) {
  return new Response(JSON.stringify(value), { status });
}

function open(doc: Doc, answer: (action: Action) => Response) {
  vi.stubGlobal("fetch", (_path: string, init: RequestInit) => {
    if (typeof init.body !== "string")
      throw new Error("Expected a JSON request");
    return Promise.resolve(answer(JSON.parse(init.body) as Action));
  });
  const props: BrowseProps = {
    bot,
    engine: {
      status: "online",
      key: "fake-device-key-for-memory-tests",
      deviceId: 1n,
      bots: [bot],
      nodes: [],
      devices: [],
      events: [],
      defaultBrowser: false,
      error: null,
      createBot: vi.fn(),
      pair: vi.fn(),
      disconnect: vi.fn(),
      send: vi.fn(),
      decide: vi.fn(),
      cancel: vi.fn(),
      grant: vi.fn(),
      revoke: vi.fn(),
      refresh: vi.fn(),
    },
    profile: {
      name: bot.name,
      bio: "",
      photo: "",
      look: "",
      created_at: now,
      user: shared,
      soul: { ...note, id: 9, title: "SOUL", role: "soul" },
      memory: { ...note, id: 10, title: "MEMORY", role: "memory" },
    },
    onSource: vi.fn(),
    onOpen: vi.fn(),
    onChanged: vi.fn(),
    onClose: vi.fn(),
    onNewChat: vi.fn(),
    onSettings: vi.fn(),
  };
  const onBack = vi.fn();
  render(<MemoryDetail {...props} id={doc.id} onBack={onBack} />);
  const user = userEvent.setup();
  const press = async (name: string | RegExp) =>
    user.click(await screen.findByRole("button", { name }));
  return { user, press, onBack };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("memory detail", () => {
  it("keeps a conflicting edit available to copy and does not retry it against the latest version", async () => {
    const writes: Action[] = [];
    const latest = { ...note, version: 12, content: "Lunch moved to one." };
    const { user, press } = open(note, (action) => {
      if (action.op === "read")
        return reply(writes.length === 0 ? note : latest);
      writes.push(action);
      if (action.version !== latest.version)
        return reply({ error: "conflict" }, 409);
      return reply({ ...latest, version: 13, content: action.content });
    });
    await press("Edit");
    const draft = screen.getByRole("textbox", { name: "Memory content" });
    await user.clear(draft);
    await user.type(draft, "Lunch is later.");
    await press("Save changes");
    expect(await screen.findByRole("alert")).toHaveTextContent(/changed/);
    expect(draft).toHaveValue("Lunch is later.");
    await press("Reload latest");
    expect(await screen.findByText(latest.content)).toBeVisible();
    expect(writes).toEqual([
      {
        op: "edit",
        bot_id: bot.id,
        id: note.id,
        version: 11,
        content: "Lunch is later.",
      },
    ]);
    await press("Edit");
    const revised = screen.getByRole("textbox");
    expect(revised).toHaveValue(latest.content);
    await user.clear(revised);
    await user.type(revised, "Lunch moved to one. On Monday.");
    await press("Save changes");
    expect(
      await screen.findByText("Lunch moved to one. On Monday."),
    ).toBeVisible();
  });

  it.each([
    {
      doc: { ...note, id: 10, role: "memory", title: "MEMORY" },
      body: `${"기".repeat(21_845)} `,
    },
    { doc: shared, body: ` ${"나".repeat(2730)} ` },
  ] as const)(
    "keeps the full $doc.title draft and enforces its UTF-8 limit",
    async ({ doc, body }) => {
      const writes: Action[] = [];
      const { press } = open(doc, (action) => {
        if (action.op === "read") return reply(doc);
        writes.push(action);
        return reply({ ...doc, content: action.content, version: 12 });
      });
      await press("Edit");
      const draft = screen.getByRole("textbox", { name: "Memory content" });
      fireEvent.change(draft, { target: { value: `${body}!` } });
      await press("Save changes");
      expect(await screen.findByRole("alert")).toHaveTextContent(/Shorten/);
      expect(draft).toHaveValue(`${body}!`);
      expect(writes).toEqual([]);
      fireEvent.change(draft, { target: { value: body } });
      await press("Save changes");
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(writes).toMatchObject([{ op: "edit", id: doc.id, content: body }]);
    },
  );

  it("asks before an edit is dropped, and goes on where it was", async () => {
    const answer = vi.fn(() => reply(note));
    const { user, press } = open(note, answer);
    await press("Edit");
    const draft = screen.getByRole("textbox", { name: "Memory content" });
    await user.type(draft, " Bring bread.");
    await user.keyboard("{Escape}");
    await press("Keep editing");
    await waitFor(() => {
      expect(draft).toHaveFocus();
    });
    expect(draft).toHaveValue(`${note.content} Bring bread.`);
    await press("Close");
    await press("Discard");
    await waitFor(() => {
      expect(draft).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Edit" })).toHaveFocus();
    });
    // Only the memory was read.
    expect(answer).toHaveBeenCalledTimes(1);
  });

  it("keeps the shared memory on cancel and only clears the reviewed version", async () => {
    const writes: Action[] = [];
    const { press, onBack } = open(shared, (action) => {
      if (action.op === "read") return reply(shared);
      writes.push(action);
      return reply({});
    });
    await press("Forget");
    await press("Cancel");
    expect(writes).toEqual([]);
    await press("Forget");
    await press("Clear shared profile");
    await waitFor(() => {
      expect(onBack).toHaveBeenCalledOnce();
    });
    expect(writes).toEqual([
      { op: "forget", bot_id: bot.id, id: shared.id, version: shared.version },
    ]);
  });

  it("only shows a skill of an engine without shared ones", async () => {
    const skill = { ...note, skill: true, content: "Check delivery dates." };
    open(skill, () => reply(skill));
    expect(await screen.findByText(skill.content)).toBeVisible();
    expect(screen.getByText("Skill · Read only")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: /Edit|Forget|Delete|Use for/ }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("switch")).not.toBeInTheDocument();
  });

  it("shows the full disabled skill and how to shorten it before enabling", async () => {
    const skill = { ...note, skill: true, content: `${"법".repeat(21_845)}!` };
    open(skill, () => reply(skill));
    expect(await screen.findByText(/too long to enable/iu)).toHaveTextContent(
      /8,192 bytes/u,
    );
    expect(screen.getByRole("tabpanel", { name: "Read" })).toHaveTextContent(
      skill.content,
    );
  });

  it("moves from a memory to its source message and back with the arrow keys", async () => {
    const preview = "Let's have lunch at noon.";
    const { user } = open(note, ({ op }) => {
      if (op === "sources")
        return reply({
          items: [{ cursor: 4, session_id: 3, created_at_ms: 0, preview }],
        });
      return reply(note);
    });
    const read = await screen.findByRole("tab", {
      name: "Read",
      selected: true,
    });
    await user.click(read);
    await user.keyboard("{ArrowRight}");
    expect(
      screen.getByRole("tab", { name: "Sources", selected: true }),
    ).toHaveFocus();
    expect(await screen.findByText(preview)).toBeVisible();
    expect(
      screen.queryByRole("tabpanel", { name: "Read" }),
    ).not.toBeInTheDocument();

    await user.keyboard("{ArrowLeft}");
    expect(read).toHaveFocus();
    expect(screen.getByRole("tabpanel", { name: "Read" })).toHaveTextContent(
      note.content,
    );
    expect(
      screen.queryByRole("button", { name: preview }),
    ).not.toBeInTheDocument();
  });

  it("moves directly from Read to History for the shared profile", async () => {
    const { user } = open(shared, ({ op }) => {
      if (op === "history")
        return reply({
          items: [{ version: shared.version, updated_at: now }],
          total: 1,
        });
      return reply(shared);
    });
    await user.click(await screen.findByRole("tab", { name: "Read" }));
    expect(
      screen.queryByRole("tab", { name: "Sources" }),
    ).not.toBeInTheDocument();
    await user.keyboard("{ArrowRight}");
    expect(
      screen.getByRole("tab", { name: "History", selected: true }),
    ).toHaveFocus();
    expect(
      await screen.findByRole("button", { name: /^Version 11\b.*current/i }),
    ).toBeVisible();
  });

  it("keeps an older page’s revision read-only even when the latest document is editable", async () => {
    const versions = Array.from({ length: note.version }, (_, i) => ({
      version: note.version - i,
      updated_at: now,
    }));
    const { user, press } = open(
      note,
      ({ op, offset = 0, limit = 0, version }) => {
        if (op === "history")
          return reply({
            items: versions.slice(offset, offset + limit),
            total: versions.length,
          });
        return reply(
          version === 1 ? { ...note, version, content: "Original note" } : note,
        );
      },
    );
    await user.click(await screen.findByRole("tab", { name: "History" }));
    expect(
      await screen.findByRole("button", { name: /^Version 11\b.*current/i }),
    ).toBeVisible();
    await press("Older");
    expect(await screen.findByText("11–11 of 11")).toBeVisible();
    expect(screen.getByRole("button", { name: "Older" })).toBeDisabled();
    await press(/^Version 1\b/);
    expect(await screen.findByText("Original note")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: /Edit|Forget/ }),
    ).not.toBeInTheDocument();
    await press("Current version");
    expect(await screen.findByText(note.content)).toBeVisible();
    expect(screen.getByRole("button", { name: "Edit" })).toBeEnabled();
    await user.click(await screen.findByRole("tab", { name: "History" }));
    await press("Newer");
    expect(await screen.findByText("1–10 of 11")).toBeVisible();
    expect(screen.getByRole("button", { name: "Newer" })).toBeDisabled();
  });
});
