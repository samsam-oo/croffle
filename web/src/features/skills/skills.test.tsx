import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor } from "@testing-library/react";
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
    visibility: fields["shared"] === true ? "all" : "owner",
    bot_ids: null as readonly number[] | null,
    bot_id: 1 as number | null,
    updated_at: NOW,
    ...fields,
  };
}
type Kept = ReturnType<typeof skill>;
type Fields = Partial<Kept> & {
  readonly op: string;
  readonly q?: string;
  readonly include_private?: boolean;
};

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
  if (body.op === "list") {
    const query = body.q?.toLocaleLowerCase() ?? "";
    return page(
      engine.skills.filter(
        (kept) =>
          ((body.include_private ?? false) || kept.shared) &&
          [
            kept.title,
            kept.summary,
            kept.content,
            ...BOTS.filter(
              (bot) =>
                kept.visibility === "all" ||
                bot.id === kept.bot_id ||
                kept.bot_ids?.includes(bot.id),
            ).map((bot) => bot.name),
          ].some((text) => text.toLocaleLowerCase().includes(query)),
      ),
    );
  }
  if (body.op === "history") {
    const found = engine.skills.find(({ id }) => id === body.id);
    return page(found === undefined ? [] : [found, { ...found, version: 2 }]);
  }
  const found = engine.skills.find(({ id }) => id === body.id);
  if (body.op === "read") {
    return found === undefined
      ? Response.json({ error: "invalid" }, { status: 400 })
      : Response.json({
          ...found,
          ...(body.version === 2
            ? { version: 2, content: "Earlier steps." }
            : {}),
          current_version: found.version,
        });
  }
  engine.writes.push(body);
  const refused = engine.refuse?.();
  engine.refuse = null;
  if (refused !== undefined) return refused;
  const { op, ...fields } = body;
  if (op === "create") {
    const made = skill({
      version: 1,
      ...fields,
      shared: fields.visibility !== "owner",
      id: 50,
    });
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
        : op === "visibility"
          ? {
              visibility: body.visibility ?? found.visibility,
              bot_ids: body.bot_ids ?? null,
              shared: body.visibility !== "owner",
            }
          : {
              shared: op === "promote",
              visibility: op === "promote" ? "all" : "owner",
              bot_ids: null,
              bot_id: body.bot_id ?? found.bot_id,
            }),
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
        visibility: "all",
        enabled: true,
        bot_id: 1,
      },
    ]);
  });

  it("shares one with all bots and restores its owner-only scope without changing activation", async () => {
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    await user.click(screen.getByRole("radio", { name: "All bots" }));
    expect(engine.writes).toEqual([]);
    await user.click(await button("Use for all bots"));
    await waitFor(() => {
      expect(screen.getByRole("radio", { name: "All bots" })).toBeEnabled();
    });
    await user.click(screen.getByRole("radio", { name: "This bot only" }));
    expect(
      await screen.findByRole("combobox", { name: "Bot" }),
    ).toHaveTextContent("Helper");
    expect(engine.writes).toHaveLength(1);
    await user.click(await button("Use for one bot only"));
    await waitFor(() => {
      expect(engine.writes).toEqual([
        { op: "visibility", id: 7, version: 3, visibility: "all" },
        { op: "demote", id: 7, version: 3, bot_id: 1 },
      ]);
    });
    expect(engine.skills[0]?.enabled).toBe(true);
  });

  it("offers a new owner when the original bot is gone", async () => {
    engine.skills = [skill({ shared: true, bot_id: null })];
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    await user.click(screen.getByRole("radio", { name: "This bot only" }));
    const bots = await screen.findByRole("combobox", { name: "Bot" });
    await pickOption(user, bots, "Second");
    await user.click(await button("Use for one bot only"));
    await waitFor(() => {
      expect(engine.writes).toEqual([
        { op: "demote", id: 7, version: 3, bot_id: 2 },
      ]);
    });
  });

  it.each(["all", "selected"])(
    "reassigns a %s skill to a different sole bot only after confirmation",
    async (visibility) => {
      engine.skills = [
        skill({
          shared: true,
          visibility,
          bot_ids: visibility === "selected" ? [2] : null,
        }),
      ];
      const user = await openProfile();
      await user.click(await button(/^Backup check/));
      await user.click(screen.getByRole("radio", { name: "This bot only" }));
      const bots = await screen.findByRole("combobox", { name: "Bot" });
      expect(bots).toHaveTextContent("Helper");
      await pickOption(user, bots, "Second");
      expect(engine.writes).toEqual([]);
      await user.click(await button("Use for one bot only"));
      await waitFor(() => {
        expect(engine.writes).toEqual([
          { op: "demote", id: 7, version: 3, bot_id: 2 },
        ]);
      });
      expect(await screen.findByText("No skills yet.")).toBeVisible();
      expect(engine.skills[0]).toMatchObject({
        visibility: "owner",
        bot_id: 2,
        enabled: true,
      });
    },
  );

  it("keeps explicitly selected bots distinct from all bots, including after every current bot is chosen", async () => {
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    await user.click(screen.getByRole("radio", { name: "Selected bots" }));
    const second = await screen.findByRole("checkbox", { name: "Second" });
    await waitFor(() => {
      expect(second).toBeEnabled();
    });
    await user.click(second);
    await waitFor(() => {
      expect(engine.skills[0]?.bot_ids).toEqual([2]);
    });
    expect(screen.getByRole("checkbox", { name: "Helper" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Second" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "Selected bots" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "All bots" })).not.toBeChecked();
    expect(engine.writes.at(-1)).toEqual({
      op: "visibility",
      id: 7,
      version: 3,
      visibility: "selected",
      bot_ids: [2],
    });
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
    expect(screen.getByRole("radio", { name: "All bots" })).toBeDisabled();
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
    await button(/^Backup check/);
    await user.click(await button("New skill"));
    await user.type(await field("Title"), "backup check");
    await user.type(await field("When to use it"), "Always.");
    await user.type(await field("Steps"), "Look.");
    engine.refuse = conflict;
    await user.click(await button("Create skill"));
    expect(await screen.findByText(/already has this title/)).toBeVisible();
    expect(await field("Steps")).toHaveValue("Look.");
    expect(engine.writes[0]).toMatchObject({ visibility: "all" });
  });

  it("follows another device's changes to private and shared skills", async () => {
    engine.skills = [skill({ shared: true })];
    const view = render(settings());
    await button(/^Backup check/);
    engine.skills = [skill({ shared: true, title: "Renamed" })];
    view.rerender(settings([changed(5n, 1n)]));
    await act(() => Promise.resolve());
    expect(await button(/^Renamed/)).toBeVisible();
    view.rerender(settings([changed(5n, 1n), changed(6n, 0n)]));
    expect(await button(/^Renamed/)).toBeVisible();
  });

  it("searches skill content and eligible bot names, including private skills", async () => {
    engine.skills = [
      skill({
        id: 7,
        title: "Private process",
        content: "A distinctive recovery procedure.",
      }),
      skill({
        id: 8,
        title: "Other process",
        bot_id: 2,
        content: "Different steps.",
      }),
    ];
    const user = userEvent.setup();
    render(settings());
    expect(await button(/^Private process/)).toBeVisible();
    const search = screen.getByRole("textbox", {
      name: "Search skill titles, content and bots",
    });
    await user.type(search, "distinctive");
    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name: /^Other process/ }),
      ).toBeNull();
    });
    expect(await button(/^Private process/)).toBeVisible();
    await user.clear(search);
    await user.type(search, "Second");
    expect(await button(/^Other process/)).toBeVisible();
    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name: /^Private process/ }),
      ).toBeNull();
    });
  });

  it("keeps selected scope and leaves newly created bots unchecked", async () => {
    engine.skills = [
      skill({ shared: true, visibility: "selected", bot_ids: [2] }),
    ];
    const view = render(settings());
    await userEvent.setup().click(await button(/^Backup check/));
    expect(
      await screen.findByRole("checkbox", { name: "Second" }),
    ).toBeChecked();
    view.rerender(
      <SkillsPage
        engineKey={KEY}
        online
        bots={[...BOTS, { id: 3, name: "Future", sessionId: 13n }]}
        botId={undefined}
      />,
    );
    expect(
      await screen.findByRole("checkbox", { name: "Future" }),
    ).not.toBeChecked();
    expect(screen.getByRole("radio", { name: "Selected bots" })).toBeChecked();
    expect(engine.writes).toEqual([]);
  });

  it("reads earlier versions without offering changes to that version", async () => {
    const user = userEvent.setup();
    render(settings());
    await user.click(await button(/^Backup check/));
    await user.click(await screen.findByRole("tab", { name: "History" }));
    await user.click(await button(/^Version 2/));
    expect(await screen.findByText("Earlier steps.")).toBeVisible();
    expect(screen.queryByRole("switch", { name: "Enabled" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Edit" })).toBeNull();
    expect(engine.writes).toEqual([]);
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
    expect(await screen.findByText("No skills yet.")).toBeVisible();
    await waitFor(() => {
      expect(window.location.pathname).toBe("/settings/skills");
    });
    expect(engine.writes).toEqual([{ op: "delete", id: 7, version: 3 }]);
  });
});
