import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { pickOption } from "../../test/select";
import type { Bot, ChatEvent, Engine } from "../connection";
import { BotProfile } from "../profile/BotProfile";
import { SkillsPage } from "./SkillsPage";

const KEY = "fake-device-key-for-tests-only";
const NOW = "2026-12-30T10:00:00.000Z";
const BOTS: readonly Bot[] = [
  { id: 1, name: "Helper", sessionId: 11n },
  { id: 2, name: "Second", sessionId: 12n },
];

function skill(fields: Record<string, unknown> = {}) {
  return {
    id: 7,
    version: 3,
    title: "Backup check",
    summary: "Before a risky change.",
    content: "Read the reports.",
    enabled: true,
    shared: false,
    bot_id: 1 as number | null,
    updated_at: NOW,
    ...fields,
  };
}
type Kept = ReturnType<typeof skill>;
type Fields = Partial<Kept> & { readonly op: string };

/** The engine's skills, what it was asked to change, and its next refusal. */
const engine = {
  skills: [] as Kept[],
  writes: [] as Fields[],
  refuse: null as (() => Response) | null,
};

const conflict = () => Response.json({ error: "conflict" }, { status: 409 });

function document(kept: object) {
  return {
    status: "active",
    tags: [],
    links: [],
    backlinks: [],
    related: [],
    content: "",
    summary: "",
    version: 1,
    created_at: NOW,
    updated_at: NOW,
    role: null,
    skill: false,
    ...kept,
  };
}

function page(items: readonly object[]) {
  return Response.json({ total: items.length, items });
}

function profile(body: Fields & { readonly section?: string }): Response {
  const bot = body.bot_id;
  if (body.op === "get") {
    return Response.json({
      name: "Helper",
      bio: "",
      photo: "",
      look: "",
      created_at: NOW,
      soul: document({ id: 91, title: "SOUL", role: "soul" }),
      memory: document({ id: 92, title: "MEMORY", role: "memory" }),
      user: document({ id: 93, title: "USER", role: "user" }),
    });
  }
  if (body.op === "read") {
    const found = engine.skills.find(({ id }) => id === body.id);
    return found === undefined
      ? Response.json({ error: "invalid" }, { status: 400 })
      : Response.json(document({ ...found, skill: true }));
  }
  return page(
    body.section === "skills"
      ? engine.skills
          .filter(({ shared, bot_id }) => shared || bot_id === bot)
          .map((found) =>
            document({ ...found, snippet: "", overridden: false }),
          )
      : [],
  );
}

function answer(body: Fields): Response {
  if (body.op === "list")
    return page(engine.skills.filter(({ shared }) => shared));
  const found = engine.skills.find(({ id }) => id === body.id);
  if (body.op === "read") {
    return found === undefined
      ? Response.json({ error: "invalid" }, { status: 400 })
      : Response.json({ ...found, current_version: found.version });
  }
  engine.writes.push(body);
  const refused = engine.refuse?.();
  engine.refuse = null;
  if (refused !== undefined) return refused;
  const { op, ...fields } = body;
  if (op === "create") {
    const made = skill({ version: 1, ...fields, id: 50 });
    engine.skills = [...engine.skills, made];
    return Response.json(made);
  }
  if (found === undefined || found.version !== body.version) return conflict();
  if (op === "delete") {
    engine.skills = engine.skills.filter((other) => other !== found);
    return Response.json({});
  }
  const next = {
    ...found,
    ...(op === "update"
      ? { ...fields, version: found.version + 1 }
      : op === "enable" || op === "disable"
        ? { enabled: op === "enable" }
        : { shared: op === "promote", bot_id: body.bot_id ?? found.bot_id }),
  };
  engine.skills = engine.skills.map((other) =>
    other === found ? next : other,
  );
  return Response.json(next);
}

beforeEach(() => {
  Object.assign(engine, { skills: [skill()], writes: [], refuse: null });
  window.history.replaceState(null, "", "/settings/skills");
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    const body = JSON.parse(init.body as string) as Fields;
    return Promise.resolve(
      path === "/api/skills" ? answer(body) : profile(body),
    );
  });
});

const button = (name: string | RegExp) => screen.findByRole("button", { name });
const field = (name: string) => screen.findByRole("textbox", { name });

/** The Skills tab of the profile of Helper. */
async function openProfile() {
  const user = userEvent.setup();
  const connected: Engine = {
    status: "online",
    key: KEY,
    deviceId: 1n,
    bots: [...BOTS],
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
  };
  render(
    <BotProfile
      engine={connected}
      bot={{ id: 1, name: "Helper", sessionId: 11n }}
      onClose={vi.fn()}
      onNewChat={vi.fn()}
      onSettings={vi.fn()}
      onSource={vi.fn()}
    />,
  );
  await user.click(await screen.findByRole("tab", { name: "Skills" }));
  return user;
}

describe("the skills of a bot", () => {
  it("makes one for all bots, on at once, and lists it as such", async () => {
    engine.skills = [];
    const user = await openProfile();
    await user.click(await button("New skill"));
    await user.type(await field("Title"), " Release notes ");
    await user.type(await field("When to use it"), "For a release.");
    await user.type(await field("Steps"), "Collect the changes.");
    await user.click(screen.getByRole("radio", { name: "All bots" }));
    await user.click(await button("Create skill"));
    const row = await button(/^Release notes/);
    expect(row).toHaveTextContent("All bots");
    expect(row).toHaveTextContent("Enabled");
    expect(engine.writes).toEqual([
      {
        op: "create",
        title: "Release notes",
        summary: "For a release.",
        content: "Collect the changes.",
        shared: true,
        enabled: true,
        bot_id: 1,
      },
    ]);
  });

  it("shares one with all bots and leaves it to another, whose it is then", async () => {
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    await user.click(await button("Use for all bots"));
    await user.click(
      within(
        await screen.findByRole("dialog", { name: /for all bots/ }),
      ).getByRole("button", { name: "Use for all bots" }),
    );
    await user.click(await button("Use for one bot only…"));
    const bots = await screen.findByRole("combobox", { name: "Bot" });
    expect(bots).toHaveTextContent("Helper");
    await pickOption(user, bots, "Second");
    await user.click(await button("Use for one bot only"));
    expect(await screen.findByText("No skills yet.")).toBeVisible();
    await waitFor(() => {
      expect(screen.queryByText("Read the reports.")).toBeNull();
    });
    expect(engine.writes).toEqual([
      { op: "promote", id: 7, version: 3 },
      { op: "demote", id: 7, version: 3, bot_id: 2 },
    ]);
  });

  it("offers this bot when the one a shared skill was made for is gone", async () => {
    engine.skills = [skill({ shared: true, bot_id: null })];
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    await user.click(await button("Use for one bot only…"));
    expect(
      await screen.findByRole("combobox", { name: "Bot" }),
    ).toHaveTextContent("Helper");
  });

  it("sends only what was edited, and keeps it when the skill changed meanwhile", async () => {
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    await user.click(await button("Edit"));
    const steps = await field("Steps");
    expect(steps).toHaveValue("Read the reports.");
    await user.type(steps, " Compare them.");
    engine.skills = [skill({ version: 4, summary: "Changed elsewhere." })];
    await user.click(await button("Save"));
    expect(
      await screen.findByText(/What you typed is still here/),
    ).toBeVisible();
    expect(steps).toHaveValue("Read the reports. Compare them.");
    expect(await field("When to use it")).toHaveValue("Changed elsewhere.");
    await user.click(await button("Save"));
    expect(
      await screen.findByText("Read the reports. Compare them."),
    ).toBeVisible();
    const edit = {
      op: "update",
      id: 7,
      content: "Read the reports. Compare them.",
      enabled: true,
    };
    expect(engine.writes).toEqual([
      { ...edit, version: 3 },
      { ...edit, version: 4 },
    ]);
  });

  it("does not turn on or share one that is too long", async () => {
    engine.skills = [
      skill({ enabled: false, content: `${"가".repeat(2730)}abc` }),
    ];
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    expect(await screen.findByText(/Too long to enable/)).toBeVisible();
    expect(screen.getByRole("switch", { name: "Enabled" })).toBeDisabled();
    expect(await button("Use for all bots")).toBeDisabled();
    await user.click(await button("Edit"));
    // Its title may still change while it stays off.
    await user.type(await field("Title"), "!");
    await user.click(await button("Save"));
    await waitFor(() => {
      expect(engine.writes).toEqual([
        {
          op: "update",
          id: 7,
          version: 3,
          title: "Backup check!",
          enabled: false,
        },
      ]);
    });
  });
});

describe("the skills in Settings", () => {
  const settings = (events: readonly ChatEvent[] = []) => (
    <SkillsPage
      engineKey={KEY}
      online
      events={events}
      bots={BOTS}
      botId={undefined}
    />
  );
  const changed = (cursor: bigint, botId: bigint) =>
    create(EventSchema, { cursor, botId, kind: "document_changed" });

  it("keeps what was typed when the name is taken", async () => {
    engine.skills = [skill({ shared: true })];
    const user = userEvent.setup();
    render(settings());
    await screen.findByText("Backup check");
    await user.click(await button("New skill"));
    await user.type(await field("Title"), "backup check");
    await user.type(await field("When to use it"), "Always.");
    await user.type(await field("Steps"), "Look.");
    engine.refuse = conflict;
    await user.click(await button("Create skill"));
    expect(await screen.findByText(/already has this title/)).toBeVisible();
    expect(await field("Steps")).toHaveValue("Look.");
    expect(engine.writes[0]).not.toHaveProperty("bot_id");
  });

  it("follows what another device changes for every bot, and only that", async () => {
    engine.skills = [skill({ shared: true })];
    const view = render(settings());
    await screen.findByText("Backup check");
    engine.skills = [skill({ shared: true, title: "Renamed" })];
    view.rerender(settings([changed(5n, 1n)]));
    await act(() => Promise.resolve());
    expect(screen.queryByText("Renamed")).toBeNull();
    view.rerender(settings([changed(5n, 1n), changed(6n, 0n)]));
    expect(await screen.findByText("Renamed")).toBeVisible();
  });

  it("deletes one after a confirmation and returns to the list", async () => {
    engine.skills = [skill({ shared: true })];
    const user = userEvent.setup();
    render(settings());
    await user.click(await button(/^Backup check/));
    expect(window.location.pathname).toBe("/settings/skills/7");
    await user.click(await button("Delete"));
    expect(engine.writes).toEqual([]);
    expect(
      await screen.findByText("It is deleted for every bot."),
    ).toBeVisible();
    await user.click(await button("Delete skill"));
    expect(await screen.findByText("No shared skills yet.")).toBeVisible();
    await waitFor(() => {
      expect(window.location.pathname).toBe("/settings/skills");
    });
    expect(engine.writes).toEqual([{ op: "delete", id: 7, version: 3 }]);
  });
});
