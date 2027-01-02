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
  readonly sort?: string;
  readonly offset?: number;
  readonly limit?: number;
  readonly action?: string;
  readonly skills?: readonly {
    readonly id: number;
    readonly version: number;
  }[];
};

/** The engine's skills, what it was asked, and its next refusal. */
const engine = {
  skills: [] as Kept[],
  lists: [] as Fields[],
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
    engine.lists.push(body);
    const query = body.q?.toLocaleLowerCase() ?? "";
    const usable = (kept: Kept, id: number) =>
      kept.visibility === "all" ||
      id === kept.bot_id ||
      kept.bot_ids?.includes(id) === true;
    const matching = engine.skills.filter(
      (kept) =>
        ((body.include_private ?? false) || kept.shared) &&
        (typeof body.bot_id !== "number" || usable(kept, body.bot_id)) &&
        [
          kept.title,
          kept.summary,
          kept.content,
          ...BOTS.filter((bot) => usable(kept, bot.id)).map((bot) => bot.name),
        ].some((text) => text.toLocaleLowerCase().includes(query)),
    );
    const found = matching.filter(
      ({ enabled }) => body.enabled === undefined || enabled === body.enabled,
    );
    const { offset = 0, limit = 50 } = body;
    const enabled = matching.filter((kept) => kept.enabled).length;
    return Response.json({
      total: found.length,
      enabled,
      disabled: matching.length - enabled,
      items: found.slice(offset, offset + limit),
    });
  }
  if (body.op === "history") {
    const found = engine.skills.find(({ id }) => id === body.id);
    if (found === undefined) return page([]);
    const { offset = 0, limit = 50 } = body;
    const versions = [found, { ...found, version: 2 }];
    return Response.json({
      total: versions.length,
      items: versions.slice(offset, offset + limit),
    });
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
  const { refuse } = engine;
  engine.refuse = null;
  const refused = refuse?.();
  if (refused !== undefined) return refused;
  if (body.op === "batch") return batch(body);
  return change(body);
}

/** Each as the engine does it alone. */
function batch({ action = "", skills = [], ...rest }: Fields): Response {
  const items: Kept[] = [];
  const failed: object[] = [];
  for (const { id, version } of skills) {
    const kept = engine.skills.find((other) => other.id === id);
    if (change({ ...rest, op: action, id, version }).ok) {
      const now = engine.skills.find((other) => other.id === id);
      if (now !== undefined) items.push(now);
    } else {
      failed.push({ id, error: kept === undefined ? "invalid" : "conflict" });
    }
  }
  return Response.json({ items, failed });
}

function change(body: Fields): Response {
  const found = engine.skills.find(({ id }) => id === body.id);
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
  Object.assign(engine, {
    skills: [skill()],
    lists: [],
    writes: [],
    refuse: null,
  });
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
  it("makes one for that bot alone, on at once, without asking who uses it", async () => {
    engine.skills = [];
    const user = await openProfile();
    await user.click(await button("New skill"));
    await user.type(await field("Title"), " Release notes ");
    await user.type(await field("When to use it"), "For a release.");
    await user.type(await field("Steps"), "Collect the changes.");
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.queryByRole("combobox", { name: "Bot" })).toBeNull();
    await user.click(await button("Create skill"));
    const row = await button(/^Release notes/);
    expect(row).not.toHaveTextContent("All bots");
    expect(row).toHaveTextContent("Enabled");
    expect(engine.writes).toEqual([
      {
        op: "create",
        title: "Release notes",
        summary: "For a release.",
        content: "Collect the changes.",
        visibility: "owner",
        enabled: true,
        bot_id: 1,
      },
    ]);
  });

  it.each([
    { visibility: "all", bot_ids: null },
    { visibility: "selected", bot_ids: [1, 2] },
  ])("edits one that other bots use too, who keep it: %o", async (scope) => {
    engine.skills = [skill({ shared: true, ...scope })];
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    await user.click(await button("Edit"));
    await field("Title");
    expect(screen.queryByRole("radio")).toBeNull();
    await user.type(await field("Steps"), " Compare them.");
    await user.click(await button("Save"));
    await waitFor(() => {
      expect(engine.skills[0]).toMatchObject({
        ...scope,
        shared: true,
        content: "Read the reports. Compare them.",
      });
    });
    expect(engine.writes).toEqual([
      {
        op: "update",
        id: 7,
        version: 3,
        content: "Read the reports. Compare them.",
        enabled: true,
      },
    ]);
  });

  it("leaves the skill of another bot once that is no longer shared", async () => {
    engine.skills = [
      skill({
        bot_id: 2,
        shared: true,
        visibility: "selected",
        bot_ids: [1],
      }),
    ];
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    await user.click(await button("Edit"));
    await user.click(await button(/^Used by/));
    await user.click(await screen.findByRole("checkbox", { name: "Helper" }));
    await user.click(await button("Stop sharing"));
    expect(await screen.findByText("No skills yet.")).toBeVisible();
    expect(engine.writes).toEqual([
      { op: "visibility", id: 7, version: 3, visibility: "owner" },
    ]);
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
    expect(await screen.findByText("Skill saved.")).toBeInTheDocument();
    // Only an edit has something to save.
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    expect(steps).toHaveValue("Read the reports. Compare them.");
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

  it("does not turn on one that is too long", async () => {
    engine.skills = [
      skill({ enabled: false, content: `${"가".repeat(2730)}abc` }),
    ];
    const user = await openProfile();
    await user.click(await button(/^Backup check/));
    expect(await screen.findByText(/Too long to enable/)).toBeVisible();
    expect(screen.getByRole("switch", { name: "Enabled" })).toBeDisabled();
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

  it("asks before closing drops an edit, unless it was taken back", async () => {
    engine.skills = [skill()];
    const user = userEvent.setup();
    render(settings());
    await user.click(await button(/^Backup check/));
    const title = await screen.findByRole("textbox", { name: "Title" });
    await user.type(title, "!");
    await user.keyboard("{Escape}");
    await user.click(await button("Keep editing"));
    expect(title).toHaveValue("Backup check!");
    await user.type(title, "{Backspace}{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull();
    });
    expect(engine.writes).toEqual([]);
  });

  /** Opens the choice of who uses Backup check. */
  async function openSharing() {
    const user = userEvent.setup();
    render(settings());
    await user.click(await button(/^Backup check/));
    await user.click(await button(/^Used by/));
    const dialog = within(
      await screen.findByRole("dialog", { name: "Which bots should use it?" }),
    );
    return {
      user,
      dialog,
      bot: (name: string) => dialog.getByRole("checkbox", { name }),
      act: (name: string) => dialog.getByRole("button", { name }),
    };
  }

  it("shares a skill with the chosen bots, with all, and with none again", async () => {
    const { user, dialog, bot, act: action } = await openSharing();
    expect(dialog.getByText(/removes links to memory documents/)).toBeVisible();
    expect(bot("Helper")).toBeChecked();
    expect(bot("Helper")).toBeDisabled();
    expect(action("Share")).toBeDisabled();
    await user.click(bot("Second"));
    expect(engine.writes).toEqual([]);
    await user.click(action("Share with 1 bot"));
    const row = await button(/^Used by.*2 bots/);
    await waitFor(() => {
      expect(row).toHaveFocus();
    });

    await user.click(row);
    await user.click(await screen.findByRole("checkbox", { name: "All bots" }));
    expect(screen.getByRole("checkbox", { name: "Second" })).toBeChecked();
    await user.click(await button("Share with all bots"));
    await user.click(await button(/^Used by.*All bots/));
    await user.click(await screen.findByRole("checkbox", { name: "All bots" }));
    await user.click(await button("Stop sharing"));
    await button(/^Used by.*Helper/);
    const write = { op: "visibility", id: 7, version: 3 };
    expect(engine.writes).toEqual([
      { ...write, visibility: "selected", bot_ids: [2] },
      { ...write, visibility: "all" },
      { ...write, visibility: "owner" },
    ]);
    expect(engine.skills[0]?.enabled).toBe(true);
  });

  it("gives a skill that is too long to no other bot, but takes it back", async () => {
    engine.skills = [
      skill({
        content: "가".repeat(2731),
        enabled: false,
        shared: true,
        visibility: "selected",
        bot_ids: [2],
      }),
    ];
    const { user, dialog, bot, act: action } = await openSharing();
    expect(dialog.getByText(/Too long to enable or share/)).toBeVisible();
    expect(bot("All bots")).toBeDisabled();
    await user.click(bot("Second"));
    await user.click(action("Stop sharing"));
    await button(/^Used by.*Helper/);
    await user.click(await button(/^Used by/));
    expect(
      await screen.findByRole("checkbox", { name: "Second" }),
    ).toBeDisabled();
  });

  it("keeps a bot for a skill whose original bot is gone", async () => {
    engine.skills = [
      skill({
        bot_id: null,
        shared: true,
        visibility: "selected",
        bot_ids: [2],
      }),
    ];
    const { user, dialog, bot, act: action } = await openSharing();
    expect(dialog.getByText(/original bot was deleted/)).toBeVisible();
    await user.click(bot("Second"));
    expect(action("Share")).toBeDisabled();
    await user.click(bot("Helper"));
    await user.click(action("Share with 1 bot"));
    await button(/^Used by.*Helper/);
    expect(engine.writes).toMatchObject([
      { visibility: "selected", bot_ids: [1] },
    ]);
  });

  it("says that the name is taken, or that the skill changed meanwhile", async () => {
    const { user, dialog, bot, act: action } = await openSharing();
    await user.click(bot("Second"));
    engine.refuse = conflict;
    await user.click(action("Share with 1 bot"));
    expect(
      await dialog.findByText(/Another shared skill already has this title/),
    ).toBeVisible();
    engine.skills = [skill({ version: 4 })];
    await user.click(action("Share with 1 bot"));
    expect(await dialog.findByText(/was changed elsewhere/)).toBeVisible();
    expect(bot("Second")).toBeChecked();
    // What is there now was not seen yet.
    expect(action("Share with 1 bot")).toBeDisabled();
    expect(engine.skills[0]?.shared).toBe(false);
  });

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
    expect(engine.writes[0]).toMatchObject({ visibility: "owner", bot_id: 1 });
  });

  it("makes one for the bot chosen there, and returns to the list", async () => {
    engine.skills = [];
    const user = userEvent.setup();
    render(settings());
    await screen.findByText("No skills yet.");
    await user.click(await button("New skill"));
    await user.type(await field("Title"), "Release notes");
    await user.type(await field("When to use it"), "For a release.");
    await user.type(await field("Steps"), "Collect the changes.");
    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Bot" }),
      "Second",
    );
    await user.click(await button("Create skill"));
    expect(await button(/^Release notes/)).toBeVisible();
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(window.location.pathname).toBe("/settings/skills");
    expect(engine.writes).toMatchObject([{ visibility: "owner", bot_id: 2 }]);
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

  it("reads earlier versions without offering changes to that version", async () => {
    const user = userEvent.setup();
    render(settings());
    await user.click(await button(/^Backup check/));
    await user.click(await button(/^Earlier versions/));
    await user.click(await button(/^Version 2/));
    const earlier = within(
      await screen.findByRole("dialog", { name: "Version 2" }),
    );
    expect(await earlier.findByText("Earlier steps.")).toBeVisible();
    expect(earlier.queryByRole("switch")).toBeNull();
    expect(earlier.queryByRole("textbox")).toBeNull();
    expect(engine.writes).toEqual([]);
  });

  it("deletes one after a confirmation and returns to the list", async () => {
    engine.skills = [skill({ shared: true })];
    const user = userEvent.setup();
    render(settings());
    await user.click(await button(/^Backup check/));
    expect(window.location.pathname).toBe("/settings/skills/7");
    await user.click(await button("Delete skill"));
    expect(engine.writes).toEqual([]);
    expect(
      await screen.findByText("It is deleted for every bot."),
    ).toBeVisible();
    await user.click(
      within(await screen.findByRole("dialog", { name: /^Delete/ })).getByRole(
        "button",
        { name: "Delete skill" },
      ),
    );
    expect(await screen.findByText("No skills yet.")).toBeVisible();
    await waitFor(() => {
      expect(window.location.pathname).toBe("/settings/skills");
    });
    expect(engine.writes).toEqual([{ op: "delete", id: 7, version: 3 }]);
  });

  /** `count` skills named Skill 1, Skill 2 and so on, with these IDs. */
  const many = (count: number) =>
    Array.from({ length: count }, (_, index) =>
      skill({ id: index + 1, title: `Skill ${String(index + 1)}` }),
    );
  const box = (name: string) => screen.findByRole("checkbox", { name });
  const bar = () =>
    screen.findByRole("group", { name: "Manage the selected skills" });
  const picked = async () =>
    within(await bar()).getByText(/selected$/).textContent;

  it("asks the engine for each filter and starts over at the first page without a selection", async () => {
    engine.skills = [
      ...many(60),
      skill({ id: 99, title: "Off", enabled: false, bot_id: 2 }),
    ];
    const user = userEvent.setup();
    render(settings());
    await user.click(await box("Select Skill 1"));
    await user.click(await button("Next"));
    await button(/^Skill 60/);
    expect(engine.lists.at(-1)).toMatchObject({ offset: 50, sort: "updated" });
    expect(await picked()).toBe("1 selected");

    await user.click(await button("Disabled 1"));
    await button(/^Off/);
    expect(screen.queryByRole("button", { name: /^Skill/ })).toBeNull();
    expect(screen.queryByRole("group", { name: /^Manage/ })).toBeNull();
    expect(engine.lists.at(-1)).toMatchObject({ offset: 0, enabled: false });
    expect(await button("All 61")).toBeVisible();

    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Bot" }),
      "Second",
    );
    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Sort" }),
      "Title",
    );
    await user.click(await button("Enabled 0"));
    expect(await screen.findByText("No matching skills.")).toBeVisible();
    await waitFor(() => {
      expect(engine.lists.at(-1)).toEqual({
        op: "list",
        include_private: true,
        enabled: true,
        bot_id: 2,
        sort: "title",
        offset: 0,
        limit: 50,
      });
    });
  });

  it("turns off what was chosen on several pages, at the versions last seen", async () => {
    engine.skills = many(60);
    const user = userEvent.setup();
    const view = render(settings());
    await user.click(await box("Select Skill 2"));
    await user.click(await button("Next"));
    await user.click(await box("Select Skill 60"));
    engine.skills = engine.skills.map((kept) =>
      kept.id === 60 ? { ...kept, version: 4, title: "Skill sixty" } : kept,
    );
    view.rerender(settings([changed(5n, 1n)]));
    expect(await box("Select Skill sixty")).toBeChecked();
    await user.click(await button("Previous"));
    expect(await box("Select Skill 2")).toBeChecked();
    expect(await box("Select all skills on this page")).toHaveAttribute(
      "aria-checked",
      "mixed",
    );
    await user.click(await button("Turn off"));
    expect(await screen.findByText("2 skills changed.")).toBeVisible();
    expect(engine.writes).toEqual([
      {
        op: "batch",
        action: "disable",
        skills: [
          { id: 2, version: 3 },
          { id: 60, version: 4 },
        ],
      },
    ]);
    expect(screen.queryByRole("group", { name: /^Manage/ })).toBeNull();
    expect(
      await screen.findByRole("switch", { name: "Enable Skill 2" }),
    ).not.toBeChecked();
  });

  it("keeps only those chosen that could not be changed, and says why", async () => {
    engine.skills = many(3);
    const user = userEvent.setup();
    render(settings());
    await user.click(await box("Select all skills on this page"));
    expect(await picked()).toBe("3 selected");
    engine.skills = engine.skills.map((kept) =>
      kept.id === 2 ? { ...kept, version: 9 } : kept,
    );
    await user.click(await button("Turn off"));
    expect(await screen.findByText(/^2 skills changed\. 1 not/)).toBeVisible();
    expect(await picked()).toBe("1 selected");
    expect(await box("Select Skill 2")).toBeChecked();
    // Its new version was read since, so the same can be tried again.
    await user.click(await button("Turn off"));
    expect(await screen.findByText("1 skill changed.")).toBeVisible();
    expect(engine.writes.at(-1)).toMatchObject({
      skills: [{ id: 2, version: 9 }],
    });
  });

  it("sends at most 100 at once and keeps the rest chosen when that stops", async () => {
    engine.skills = many(120);
    const user = userEvent.setup();
    render(settings());
    for (const turn of [true, true, false]) {
      await user.click(await box("Select all skills on this page"));
      if (turn) {
        await user.click(await button("Next"));
        await waitFor(async () => {
          expect(await box("Select all skills on this page")).not.toBeChecked();
        });
      }
    }
    expect(await picked()).toBe("120 selected");
    // The first hundred go through, and then the engine is gone.
    engine.refuse = () => {
      engine.refuse = () =>
        Response.json({ error: "unavailable" }, { status: 503 });
      return batch(engine.writes[0] ?? { op: "batch" });
    };
    await user.click(await button("Turn off"));
    expect(await screen.findByText("100 skills changed.")).toBeVisible();
    expect(screen.getByText(/did not confirm this/)).toBeVisible();
    expect(await picked()).toBe("20 selected");
    expect(engine.writes.map((write) => write.skills?.length)).toEqual([
      100, 20,
    ]);
  });

  it("deletes the chosen skills only once that is confirmed", async () => {
    engine.skills = many(3);
    const user = userEvent.setup();
    render(settings());
    await user.click(await box("Select Skill 1"));
    await user.click(await box("Select Skill 3"));
    await user.click(await button("Delete"));
    const dialog = await screen.findByRole("dialog", {
      name: "Delete 2 skills?",
    });
    expect(engine.writes).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: /^Skill 1/ })).toBeNull();
    });
    expect(await button(/^Skill 2/)).toBeVisible();
    expect(engine.writes).toEqual([
      {
        op: "batch",
        action: "delete",
        skills: [
          { id: 1, version: 3 },
          { id: 3, version: 3 },
        ],
      },
    ]);
  });

  it("shares the chosen skills only as applied, and takes them back", async () => {
    engine.skills = [
      ...many(2),
      skill({ id: 3, title: "Skill 3", bot_id: null, shared: true }),
    ];
    const user = userEvent.setup();
    render(settings());
    await user.click(await box("Select Skill 1"));
    await user.click(await box("Select Skill 2"));
    await user.click(await button("Share"));
    const dialog = within(
      await screen.findByRole("dialog", {
        name: "Which bots should use 2 skills?",
      }),
    );
    for (const choice of dialog.getAllByRole("checkbox"))
      expect(choice).not.toBeChecked();
    expect(dialog.getByRole("button", { name: "Share" })).toBeDisabled();
    await user.click(
      dialog.getByRole("checkbox", { name: "Original bot only" }),
    );
    await user.click(dialog.getByRole("checkbox", { name: "Second" }));
    expect(
      dialog.getByRole("checkbox", { name: "Original bot only" }),
    ).not.toBeChecked();
    expect(engine.writes).toEqual([]);
    await user.click(dialog.getByRole("button", { name: "Share with 1 bot" }));
    expect(await screen.findByText("2 skills changed.")).toBeVisible();
    const chosen = [
      { id: 1, version: 3 },
      { id: 2, version: 3 },
    ];
    expect(engine.writes).toEqual([
      {
        op: "batch",
        action: "visibility",
        visibility: "selected",
        bot_ids: [2],
        skills: chosen,
      },
    ]);

    // The engine refuses the one whose original bot is gone.
    await user.click(await box("Select all skills on this page"));
    await user.click(await button("Share"));
    await user.click(
      await screen.findByRole("checkbox", { name: "Original bot only" }),
    );
    engine.refuse = () =>
      Response.json({
        items: engine.skills
          .filter(({ bot_id }) => bot_id !== null)
          .map((kept) => ({
            ...kept,
            shared: false,
            visibility: "owner",
            bot_ids: null,
          })),
        failed: [{ id: 3, error: "invalid" }],
      });
    await user.click(await button("Stop sharing"));
    expect(
      await screen.findByText(
        "2 skills changed. 1 not changed: the skill or its original bot is gone.",
      ),
    ).toBeVisible();
    expect(await picked()).toBe("1 selected");
  });

  it("does not share the own skills of the only bot chosen", async () => {
    engine.skills = [...many(1), skill({ id: 2, title: "Two", bot_id: 2 })];
    const user = userEvent.setup();
    render(settings());
    await user.click(await box("Select all skills on this page"));
    await user.click(await button("Share"));
    await user.click(await screen.findByRole("checkbox", { name: "Second" }));
    await user.click(await button("Share with 1 bot"));
    expect(await screen.findByText("2 skills changed.")).toBeVisible();
    const write = { op: "batch", action: "visibility" };
    expect(engine.writes).toEqual([
      {
        ...write,
        visibility: "selected",
        bot_ids: [2],
        skills: [{ id: 1, version: 3 }],
      },
      { ...write, visibility: "owner", skills: [{ id: 2, version: 3 }] },
    ]);
  });

  it("opens a skill over the table and returns to it as it was", async () => {
    engine.skills = many(2);
    const user = userEvent.setup();
    render(settings());
    await button(/^Skill 1/);
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(await box("Select Skill 1"));
    await user.click(await button(/^Skill 2/));
    expect(
      await screen.findByRole("dialog", { name: "Skill 2" }),
    ).toBeVisible();
    expect(window.location.pathname).toBe("/settings/skills/2");
    await user.click(await button("Close"));
    await waitFor(async () => {
      expect(await button(/^Skill 2/)).toHaveFocus();
    });
    expect(await box("Select Skill 1")).toBeChecked();
  });

  it("drops a chosen skill that is gone, and changes nothing while offline", async () => {
    engine.skills = many(2);
    const user = userEvent.setup();
    const view = render(settings());
    await user.click(await box("Select all skills on this page"));
    engine.skills = engine.skills.slice(1);
    view.rerender(settings([changed(5n, 1n)]));
    await waitFor(async () => {
      expect(await picked()).toBe("1 selected");
    });
    view.rerender(
      <SkillsPage
        engineKey={KEY}
        online={false}
        events={[changed(5n, 1n)]}
        bots={BOTS}
        botId={undefined}
      />,
    );
    expect(await button("Turn off")).toBeDisabled();
    expect(await button("Delete")).toBeDisabled();
    expect(
      screen.getByRole("switch", { name: "Enable Skill 2" }),
    ).toBeDisabled();
  });

  it("says why a switch in the table did not turn", async () => {
    const user = userEvent.setup();
    render(settings());
    engine.refuse = () => Response.json({ error: "limited" }, { status: 429 });
    const enabled = await screen.findByRole("switch", {
      name: "Enable Backup check",
    });
    await user.click(enabled);
    expect(await screen.findByRole("alert")).toHaveTextContent(/too long/);
    expect(enabled).toBeChecked();
  });
});
