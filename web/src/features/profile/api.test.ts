import { afterEach, describe, expect, it, vi } from "vitest";
import {
  editDoc,
  forgetDoc,
  listEntries,
  listHistory,
  listSources,
  loadPicture,
  loadProfile,
  readDoc,
  saveProfile,
} from "./api";

const KEY = "cd".repeat(32);
const NOW = "2026-12-01T12:00:00.000Z";
const NOTE = {
  id: 2,
  title: "Project",
  summary: "",
  status: "active",
  version: 4,
  updated_at: NOW,
  tags: [],
  links: [5],
  role: null,
};
const DOC = {
  ...NOTE,
  content: "First meeting",
  created_at: NOW,
  backlinks: [8],
  related: [
    { id: 5, title: "Notes" },
    { id: 8, title: "Next steps" },
  ],
  skill: false,
};
const PROFILE = {
  name: "Scout",
  bio: "",
  photo: "",
  look: "heart mint beret",
  created_at: NOW,
  soul: { ...DOC, id: 11, role: "soul", title: "SOUL" },
  memory: { ...DOC, id: 12, role: "memory", title: "MEMORY" },
  user: {
    ...DOC,
    id: 13,
    role: "user",
    title: "USER",
    links: [],
    backlinks: [],
    related: [],
  },
};

/** Reply with raw JSON for int64 fixtures, or serialize a regular object. */
function serve(reply: object | string, status = 200): unknown[] {
  const sent: unknown[] = [];
  const raw = typeof reply === "string" ? reply : JSON.stringify(reply);
  vi.stubGlobal("fetch", (_path: string, init: RequestInit) => {
    if (typeof init.body === "string")
      sent.push(JSON.parse(init.body) as unknown);
    return Promise.resolve(new Response(raw, { status }));
  });
  return sent;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("bot identity", () => {
  it("cannot redirect a save through extra draft fields or send the shared USER", async () => {
    const bio = "\u{10400}".repeat(160);
    const soul = "\u{10400}".repeat(16_384);
    const input = {
      name: "Scout",
      bio,
      photo: "",
      look: "crown",
      version: 4,
      soul,
    };
    const draft = { ...input, op: "forget", bot_id: 9, user: PROFILE.user };
    const sent = serve({
      ...PROFILE,
      bio,
      soul: { ...PROFILE.soul, version: 5, summary: bio, content: soul },
    });
    expect((await saveProfile(KEY, 7, draft)).soul.version).toBe(5);
    expect(sent).toEqual([{ bot_id: 7, op: "save", ...input }]);
    await expect(
      saveProfile(KEY, 7, { ...input, bio: `${bio}a` }),
    ).rejects.toMatchObject({ code: "invalid" });
    await expect(
      saveProfile(KEY, 7, { ...input, soul: `${soul}a` }),
    ).rejects.toMatchObject({ code: "invalid" });
    expect(sent).toHaveLength(1);
  });

  it("loads and saves full-size documents even when JSON escaping expands them", async () => {
    const soul = ` ${"\\".repeat(65_534)}\n`;
    const memory = `${"기".repeat(21_845)} `;
    const profile = {
      ...PROFILE,
      soul: { ...PROFILE.soul, content: soul },
      memory: { ...PROFILE.memory, content: memory },
    };
    const sent = serve(profile);
    expect(await loadProfile(KEY, 7)).toEqual(profile);
    const input = {
      name: "Maple",
      bio: "",
      photo: "",
      look: "",
      version: 4,
      soul,
    };
    await saveProfile(KEY, 7, input);
    expect(sent[1]).toEqual({ bot_id: 7, op: "save", ...input });
  });

  it("rejects a swapped shared profile before it can be edited as a bot memory", async () => {
    serve({ ...PROFILE, user: PROFILE.memory, memory: PROFILE.user });
    await expect(loadProfile(KEY, 7)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("checks the decoded photo size even at the same padded base64 length", async () => {
    const first = "/9j/" + "A".repeat(43_684);
    const picture = { photo: `${first}AAA=`, look: "" };
    serve(picture);
    await expect(loadPicture(KEY, 7)).resolves.toEqual(picture);
    for (const photo of [`${first}AAAA`, "data:image/jpeg;base64,/9j/AAAA"]) {
      serve({ ...picture, photo });
      await expect(loadPicture(KEY, 7)).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it.each([
    "",
    "monocle",
    "heart mint round-glasses beret bow-tie",
    "a",
    "a".repeat(16),
  ])("reads the look %o, also with parts it does not know", async (look) => {
    serve({ photo: "", look });
    await expect(loadPicture(KEY, 7)).resolves.toEqual({ photo: "", look });
  });

  it.each([
    undefined,
    null,
    ["beret"],
    " ",
    "beret ",
    "beret  scarf",
    "beret beret",
    "a b c d e f",
    "Beret",
    "-beret",
    "beret2",
    "beret\n",
    "a".repeat(17),
  ])("refuses the malformed look %o", async (look) => {
    serve({ photo: "", look });
    await expect(loadPicture(KEY, 7)).rejects.toMatchObject({
      code: "invalid",
    });
    serve({ ...PROFILE, look });
    await expect(loadProfile(KEY, 7)).rejects.toMatchObject({
      code: "invalid",
    });
  });
});

describe("memory browser", () => {
  it("distinguishes a disabled skill from a missing activation state", async () => {
    const entry = { ...NOTE, snippet: "Steps" };
    serve({ items: [{ ...entry, enabled: false }], total: 1 });
    const skills = await listEntries(KEY, 7, "skills", "", 0, 10);
    expect(skills.items[0]?.enabled).toBe(false);
    serve({ items: [entry], total: 1 });
    await expect(
      listEntries(KEY, 7, "skills", "", 0, 10),
    ).rejects.toMatchObject({ code: "invalid" });
    serve({ items: [{ ...entry, enabled: true }], total: 1 });
    await expect(
      listEntries(KEY, 7, "memories", "", 0, 10),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it("rejects an overfull page and does not send an unsafe document ID", async () => {
    const sent = serve({ items: [NOTE, { ...NOTE, version: 3 }], total: 2 });
    await expect(listHistory(KEY, 7, 2, 0, 1)).rejects.toMatchObject({
      code: "invalid",
    });
    await expect(forgetDoc(KEY, 7, 2 ** 53, 4)).rejects.toMatchObject({
      code: "invalid",
    });
    expect(sent).toHaveLength(1);
  });

  it("allows missing backlinks only on the exact revision requested", async () => {
    serve({ ...DOC, backlinks: undefined });
    await expect(readDoc(KEY, 7, 2, 4)).resolves.toMatchObject({
      backlinks: [],
    });
    await expect(readDoc(KEY, 7, 2, 3)).rejects.toMatchObject({
      code: "invalid",
    });
    await expect(readDoc(KEY, 7, 2)).rejects.toMatchObject({ code: "invalid" });
  });

  it.each([{ id: 3 }, { skill: undefined }, { role: "soul" }])(
    "does not offer an editable detail for a mismatched reply %o",
    async (change) => {
      serve({ ...DOC, ...change });
      await expect(readDoc(KEY, 7, 2)).rejects.toMatchObject({
        code: "invalid",
      });
    },
  );

  it("surfaces a concurrent write without retrying or replacing the version", async () => {
    const sent = serve({ error: "conflict" }, 409);
    await expect(editDoc(KEY, 7, 2, 4, "Updated")).rejects.toMatchObject({
      status: 409,
      code: "conflict",
    });
    expect(sent).toEqual([
      { bot_id: 7, op: "edit", id: 2, version: 4, content: "Updated" },
    ]);
  });

  it("preserves exact source destinations and refuses out-of-range cursors", async () => {
    const raw = `{"items":[{"cursor":9223372036854775807,"session_id":9007199254740993,"created_at_ms":1000,"preview":"Hello"}]}`;
    serve(raw);
    await expect(listSources(KEY, 7, 2)).resolves.toEqual([
      {
        cursor: 9223372036854775807n,
        session_id: 9007199254740993n,
        created_at_ms: 1000,
        preview: "Hello",
      },
    ]);
    serve(raw.replace("9223372036854775807", "9223372036854775808"));
    await expect(listSources(KEY, 7, 2)).rejects.toMatchObject({
      code: "invalid",
    });
  });
});
