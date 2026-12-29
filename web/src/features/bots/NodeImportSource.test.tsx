import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { pickOption } from "../../test/select";
import { readBotImport } from "./botImport";
import { NodeImportSource } from "./NodeImportSource";
import { discoverNodeBots, loadNodeFiles } from "./nodeImport";

function binary(body: string) {
  return new Response(body, {
    headers: { "Content-Type": "application/octet-stream" },
  });
}

const snapshot = "0123456789abcdef".repeat(2);
const desk = { id: 3, name: "Desk", online: true, scopes: 3, effective: 2 };
const laptop = { ...desk, id: 4, name: "Laptop" };
const source = () => screen.getByRole("combobox", { name: "Source" });
const detected = () => screen.findByRole("combobox", { name: "Detected bot" });
const history = () =>
  screen.getByRole("checkbox", { name: "Include chat history" });

function show(nodes = Response.json([desk])) {
  const fetcher = vi.fn<typeof fetch>().mockResolvedValueOnce(nodes);
  vi.stubGlobal("fetch", fetcher);
  const onFiles = vi.fn<(files: readonly File[]) => void>();
  const onPendingChange = vi.fn<(pending: boolean) => void>();
  const onLocalChange = vi.fn<(local: boolean) => void>();
  const onSourceChange = vi.fn<() => void>();
  const user = userEvent.setup();
  render(
    <NodeImportSource
      engineKey="device"
      onLocalChange={onLocalChange}
      onFiles={onFiles}
      onPendingChange={onPendingChange}
      onSourceChange={onSourceChange}
    />,
  );
  return {
    fetcher,
    onFiles,
    onPendingChange,
    onLocalChange,
    onSourceChange,
    user,
  };
}

/** Delay the body independently of fetch so even cancelled requests can finish. */
function pendingResponse() {
  const stream = new TransformStream<Uint8Array>();
  const writer = stream.writable.getWriter();
  return {
    response: new Response(stream.readable),
    async send(body: unknown) {
      await act(async () => {
        await writer.write(new TextEncoder().encode(JSON.stringify(body)));
        await writer.close();
      });
    },
  };
}

function discovery(folders: string[], truncated = false) {
  return Response.json({ folders, truncated });
}

async function chooseNode(reply = discovery(["Exports"])) {
  const picker = show();
  picker.fetcher.mockResolvedValueOnce(reply);
  await pickOption(picker.user, source(), "Node · Desk");
  await screen.findByRole("button", { name: "Load from node" });
  expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  return picker;
}

const load = () => screen.getByRole("button", { name: "Load from node" });

const maus = ".openmausbot/fake-bot_1";
const otherMaus = ".openmausbot-server/fake-bot_2";

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("node import", () => {
  it("lists only available sources and waits for an explicit pick even for one eligible node", async () => {
    const { fetcher, user, onLocalChange } = show(
      Response.json([
        { ...desk, id: 1, name: "Offline", online: false },
        { ...desk, id: 2, name: "Restricted", effective: 0 },
        desk,
      ]),
    );
    expect(source()).toHaveTextContent("Choose a source");
    await user.click(source());
    await screen.findByRole("option", { name: "Node · Desk" });
    expect(
      screen.getAllByRole("option").map((item) => item.textContent),
    ).toEqual(["Choose a source", "Local", "Node · Desk"]);
    expect(fetcher).toHaveBeenCalledExactlyOnceWith(
      "/api/nodes",
      expect.objectContaining({ method: "GET" }),
    );
    expect(onLocalChange).not.toHaveBeenCalled();
    fetcher.mockResolvedValueOnce(discovery(["Exports/OpenClaw"]));
    await pickOption(user, source(), "Node · Desk");
    expect(await screen.findByText("OpenClaw")).toBeVisible();
    expect(screen.queryByText(/Exports\//)).not.toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(screen.getAllByRole("combobox")).toEqual([source()]);
    expect(history()).not.toBeChecked();
    expect(load()).toBeEnabled();
    expect(onLocalChange.mock.calls).toEqual([[false]]);
    expect(fetcher).toHaveBeenCalledTimes(2);
    expect(fetcher).toHaveBeenLastCalledWith(
      "/api/nodes/3/bot-import",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ discover: true }),
      }),
    );
  });

  it("loads only on request, passes relative files to review, and scopes history consent to one folder", async () => {
    const { fetcher, user, onFiles, onSourceChange } = await chooseNode(
      discovery(["", "Exports", ".hermes"], true),
    );
    const select = await detected();
    expect(select).toHaveTextContent("Choose a bot");
    expect(screen.getByText(/Search limit reached/)).toBeVisible();
    expect(load()).toBeDisabled();
    expect(history()).toBeDisabled();
    await pickOption(user, select, "Hermes Agent");
    expect(history()).not.toBeChecked();
    await user.click(history());
    onSourceChange.mockClear();
    await pickOption(user, select, "Exports");
    expect(onSourceChange).toHaveBeenCalledOnce();
    expect(history()).not.toBeChecked();
    await user.click(history());
    expect(fetcher).toHaveBeenCalledTimes(2);
    const path = "agents/main/sessions/chat.jsonl";
    fetcher
      .mockResolvedValueOnce(Response.json({ files: [{ path, size: 3 }] }))
      .mockResolvedValueOnce(binary("안"));
    await user.click(load());
    await waitFor(() => {
      expect(onFiles).toHaveBeenCalledOnce();
    });
    const file = onFiles.mock.calls[0]?.[0][0];
    expect(file?.name).toBe("chat.jsonl");
    expect(file?.webkitRelativePath).toBe(`node/${path}`);
    expect(await file?.text()).toBe("안");
    for (const [url, init] of fetcher.mock.calls.slice(1)) {
      expect(url).toBe("/api/nodes/3/bot-import");
      expect(init?.method).toBe("POST");
      expect(new Headers(init?.headers).get("Authorization")).toBe(
        "Bearer device",
      );
      expect(init?.redirect).toBe("error");
    }
    expect(
      fetcher.mock.calls
        .slice(1)
        .map(([, init]): unknown =>
          typeof init?.body === "string" ? JSON.parse(init.body) : null,
        ),
    ).toEqual([
      { discover: true },
      { folder: "Exports", history: true },
      { folder: "Exports", history: true, path },
    ]);
  });

  it.each([".hermes", "Exports/Hermes"])(
    "sends the preview token only to read state.db from %s",
    async (folder) => {
      const { fetcher, user, onFiles } = await chooseNode(discovery([folder]));
      const files = [
        { path: "state.db", size: 3, snapshot },
        { path: "SOUL.md", size: 1 },
      ];
      fetcher
        .mockResolvedValueOnce(Response.json({ files }))
        .mockResolvedValueOnce(binary("abc"))
        .mockResolvedValueOnce(binary("x"));
      await user.click(history());
      await user.click(load());
      await waitFor(() => {
        expect(onFiles).toHaveBeenCalledOnce();
      });
      const selection = { folder, history: true };
      const bodies = fetcher.mock.calls.slice(2).map(([, init]) => init?.body);
      expect(bodies).toEqual([
        JSON.stringify(selection),
        JSON.stringify({ ...selection, path: "state.db", snapshot }),
        JSON.stringify({ ...selection, path: "SOUL.md" }),
      ]);
      expect(onFiles.mock.calls[0]?.[0][0]).toMatchObject({
        webkitRelativePath: "node/state.db",
        size: 3,
      });
    },
  );

  it("still reads an ordinary state.db without a snapshot token", async () => {
    const files = [{ path: "state.db", size: 3 }];
    const fetcher = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(Response.json({ files }))
      .mockResolvedValueOnce(binary("abc"));
    vi.stubGlobal("fetch", fetcher);
    const { signal } = new AbortController();
    const [file] = await loadNodeFiles("device", 1, ".hermes", true, signal);
    expect(await file?.text()).toBe("abc");
    expect(fetcher.mock.calls[1]?.[1]?.body).toBe(
      JSON.stringify({ folder: ".hermes", history: true, path: "state.db" }),
    );
  });

  it("distinguishes the home folder from a missing choice and keeps history opt-in", async () => {
    const { fetcher, user } = await chooseNode(discovery([""]));
    expect(screen.getByText("Home folder")).toBeVisible();
    expect(screen.getAllByRole("combobox")).toEqual([source()]);
    fetcher.mockResolvedValueOnce(Response.json({ files: [] }));
    await user.click(load());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "No supported files",
    );
    expect(fetcher).toHaveBeenLastCalledWith(
      "/api/nodes/3/bot-import",
      expect.objectContaining({
        body: JSON.stringify({ folder: "", history: false }),
      }),
    );
  });

  it("distinguishes both OpenManus installs and loads only the selected home bot", async () => {
    const { fetcher, user, onFiles } = await chooseNode(
      discovery([".hermes", ".openclaw", ".openmanus", "OpenManus"]),
    );
    const select = await detected();
    await user.click(select);
    expect(
      screen.getAllByRole("option").map((item) => item.textContent),
    ).toEqual([
      "Choose a bot",
      "Hermes Agent",
      "OpenClaw",
      "OpenManus (hidden install)",
      "OpenManus",
    ]);
    await pickOption(user, select, "OpenManus (hidden install)");
    expect(fetcher).toHaveBeenCalledTimes(2);
    const path = "app/prompt/manus.py";
    const prompt = 'SYSTEM_PROMPT = "Welcome"';
    fetcher
      .mockResolvedValueOnce(
        Response.json({ files: [{ path, size: prompt.length }] }),
      )
      .mockResolvedValueOnce(binary(prompt));
    await user.click(load());
    await waitFor(() => {
      expect(onFiles).toHaveBeenCalledOnce();
    });
    const file = onFiles.mock.calls[0]?.[0][0];
    expect(file?.webkitRelativePath).toBe(`node/${path}`);
    expect(await file?.text()).toBe(prompt);
    const selection = { folder: ".openmanus", history: false };
    expect(fetcher.mock.calls.slice(2).map(([, init]) => init?.body)).toEqual([
      JSON.stringify(selection),
      JSON.stringify({ ...selection, path }),
    ]);
  });

  it("lists OpenMausBot bots by name and loads one without offering its chats", async () => {
    const { fetcher, user, onFiles } = await chooseNode(
      Response.json({
        folders: [".hermes", maus, otherMaus],
        truncated: false,
        names: { [otherMaus]: "Pip", [maus]: "Pip" },
      }),
    );
    const select = await detected();
    await user.click(select);
    expect(
      screen.getAllByRole("option").map((item) => item.textContent),
    ).toEqual([
      "Choose a bot",
      "Hermes Agent",
      "OpenMausBot · Pip (1)",
      "OpenMausBot · Pip (2)",
    ]);
    await pickOption(user, select, "Hermes Agent");
    await user.click(history());
    await pickOption(user, select, "OpenMausBot · Pip (2)");
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    const paths = [
      "SOUL.md",
      "memory/travel plans.md",
      "memory/log/2026-12-01.md",
      "skills/maps/SKILL.md",
    ];
    fetcher.mockResolvedValueOnce(
      Response.json({ files: paths.map((path) => ({ path, size: 1 })) }),
    );
    fetcher.mockImplementation(() => Promise.resolve(binary("x")));
    await user.click(load());
    await waitFor(() => {
      expect(onFiles).toHaveBeenCalledOnce();
    });
    const selection = { folder: otherMaus, history: false };
    expect(fetcher.mock.calls.slice(2).map(([, init]) => init?.body)).toEqual([
      JSON.stringify(selection),
      ...paths.map((path) => JSON.stringify({ ...selection, path })),
    ]);
    const { items, warnings } = await readBotImport(
      onFiles.mock.calls[0]?.[0] ?? [],
    );
    expect(warnings).toEqual([]);
    expect(
      items.map((item) => [item.kind, "title" in item ? item.title : null]),
    ).toEqual([
      ["soul", null],
      ["note", "travel plans"],
      ["note", "2026-12-01"],
      ["skill", "Imported skill"],
    ]);
  });

  it.each([
    "USER.md",
    "IDENTITY.md",
    "bots.json",
    "config.json",
    "state.db",
    "history.json",
    "sessions/chat.json",
    "workspace/SOUL.md",
    "memory/.private.md",
    "memory/notes.txt",
    "memory/threads/chat.md",
    "memory/log/notes.md",
    "memory/log/2026-12-01-extra.md",
    "skills/SKILL.md",
    "skills/Maps/SKILL.md",
    "skills/maps/other/SKILL.md",
    "skills/scripts/SKILL.md",
    "skills/config/SKILL.md",
    "skills/.revisions/SKILL.md",
  ])("refuses %s from an OpenMausBot bot even with history", async (path) => {
    const fetcher = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(Response.json({ files: [{ path, size: 1 }] }));
    vi.stubGlobal("fetch", fetcher);
    const { signal } = new AbortController();
    await expect(
      loadNodeFiles("device", 1, maus, true, signal),
    ).rejects.toThrow();
    expect(fetcher).toHaveBeenCalledOnce();
  });

  it("refuses an OpenMausBot topic note from another source", async () => {
    const files = [{ path: "memory/travel.md", size: 1 }];
    const fetcher = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(Response.json({ files }));
    vi.stubGlobal("fetch", fetcher);
    const { signal } = new AbortController();
    await expect(
      loadNodeFiles("device", 1, ".openclaw", false, signal),
    ).rejects.toThrow();
    expect(fetcher).toHaveBeenCalledOnce();
  });

  it("keeps duplicate bot names distinct without exposing or changing their paths", async () => {
    const { fetcher, user } = await chooseNode(
      discovery([".openclaw", "two/OpenClaw", "OpenClaw (1)"]),
    );
    const select = await detected();
    await user.click(select);
    expect(
      screen.getAllByRole("option").map((item) => item.textContent),
    ).toEqual(["Choose a bot", "OpenClaw (2)", "OpenClaw (3)", "OpenClaw (1)"]);
    await pickOption(user, select, "OpenClaw (3)");
    fetcher.mockResolvedValueOnce(new Response(null, { status: 403 }));
    await user.click(load());
    expect(await screen.findByRole("alert")).toHaveTextContent("Files access");
    expect(fetcher).toHaveBeenLastCalledWith(
      "/api/nodes/3/bot-import",
      expect.objectContaining({
        body: JSON.stringify({ folder: "two/OpenClaw", history: false }),
      }),
    );
  });

  it.each([
    { reply: discovery([]), message: /No bots found.*home folder.*restart/ },
    { reply: discovery([], true), message: "Search limit reached" },
    {
      reply: new Response("private details", { status: 503 }),
      message: "Could not search",
    },
    { reply: discovery(["valid", "../home"]), message: "Could not search" },
  ])(
    "offers only discovery retry without usable matches (#$#)",
    async ({ reply, message }) => {
      const { fetcher, user } = show();
      fetcher.mockResolvedValueOnce(reply);
      await pickOption(user, source(), "Node · Desk");
      const retry = await screen.findByRole("button", { name: "Search again" });
      expect(screen.getByRole("status")).toHaveTextContent(message);
      expect(screen.queryByText(/private details/)).not.toBeInTheDocument();
      expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
      expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
      expect(
        screen.queryByRole("button", { name: "Load from node" }),
      ).not.toBeInTheDocument();
      expect(screen.getAllByRole("combobox")).toEqual([source()]);
      expect(fetcher).toHaveBeenCalledTimes(2);
      fetcher.mockResolvedValueOnce(discovery([".hermes"]));
      retry.focus();
      await user.keyboard("{Enter}");
      expect(await screen.findByText("Hermes Agent")).toBeVisible();
      expect(history()).not.toBeChecked();
      expect(load()).toBeEnabled();
      expect(fetcher).toHaveBeenLastCalledWith(
        "/api/nodes/3/bot-import",
        expect.objectContaining({ body: JSON.stringify({ discover: true }) }),
      );
    },
  );

  it("keeps Local usable while listing nodes and after a failed refresh", async () => {
    const list = pendingResponse();
    const { user, fetcher, onLocalChange } = show(list.response);
    await pickOption(user, source(), "Local");
    expect(onLocalChange.mock.calls).toEqual([[true]]);
    await list.send([]);
    fetcher.mockResolvedValueOnce(new Response(null, { status: 503 }));
    await user.click(screen.getByRole("button", { name: "Refresh nodes" }));
    expect(source()).toHaveTextContent("Local");
    expect(onLocalChange.mock.calls).toEqual([[true]]);
    expect(fetcher).toHaveBeenCalledTimes(2);
  });

  it("explains missing nodes and retries without searching any computer", async () => {
    const { fetcher, user } = show(Response.json([]));
    expect(await screen.findByText(/No connected node/)).toBeVisible();
    const refresh = screen.getByRole("button", { name: "Refresh nodes" });
    fetcher.mockRejectedValueOnce(new Error("offline"));
    await user.click(refresh);
    expect(await screen.findByText(/Could not list nodes/)).toBeVisible();
    fetcher.mockResolvedValueOnce(Response.json([desk]));
    await user.click(refresh);
    await user.click(source());
    expect(
      await screen.findByRole("option", { name: "Node · Desk" }),
    ).toBeVisible();
    expect(fetcher.mock.calls.map(([url]) => url)).toEqual([
      "/api/nodes",
      "/api/nodes",
      "/api/nodes",
    ]);
  });

  it("ignores stale discovery and clears history when switching computers", async () => {
    const { fetcher, user } = show(Response.json([desk, laptop]));
    const search = pendingResponse();
    fetcher
      .mockResolvedValueOnce(search.response)
      .mockResolvedValueOnce(discovery(["New"]));
    await pickOption(user, source(), "Node · Desk");
    expect(
      screen.queryByRole("button", { name: "Load from node" }),
    ).not.toBeInTheDocument();
    await pickOption(user, source(), "Node · Laptop");
    expect(fetcher.mock.calls[1]?.[1]?.signal?.aborted).toBe(true);
    expect(fetcher.mock.calls[2]?.[0]).toBe("/api/nodes/4/bot-import");
    expect(await screen.findByText("New")).toBeVisible();
    await user.click(history());
    await search.send({ folders: ["Stale"], truncated: false });
    expect(await screen.findByText("New")).toBeVisible();
    expect(history()).toBeChecked();
    fetcher.mockResolvedValueOnce(discovery(["Old"]));
    await pickOption(user, source(), "Node · Desk");
    expect(await screen.findByText("Old")).toBeVisible();
    expect(history()).not.toBeChecked();
  });

  it("stops a pending manifest on switching to Local, even when the response arrives later", async () => {
    const { fetcher, user, onFiles, onPendingChange, onLocalChange } =
      await chooseNode();
    const manifest = pendingResponse();
    fetcher.mockResolvedValueOnce(manifest.response);
    await user.click(load());
    await pickOption(user, source(), "Local");
    expect(fetcher.mock.calls[2]?.[1]?.signal?.aborted).toBe(true);
    await manifest.send({ files: [{ path: "SOUL.md", size: 1 }] });
    expect(onPendingChange.mock.calls).toEqual([[true], [false]]);
    expect(onLocalChange.mock.calls).toEqual([[false], [true]]);
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    expect(fetcher).toHaveBeenCalledTimes(3);
    expect(onFiles).not.toHaveBeenCalled();
  });

  it("cancels a download without exposing a partial batch or following the next path", async () => {
    const { fetcher, user, onFiles, onPendingChange } = await chooseNode();
    fetcher
      .mockResolvedValueOnce(
        Response.json({
          files: [
            { path: "SOUL.md", size: 1 },
            { path: "MEMORY.md", size: 1 },
          ],
        }),
      )
      .mockImplementationOnce((_, init) =>
        Promise.resolve(
          new Response(
            new ReadableStream<Uint8Array>({
              start(controller) {
                controller.enqueue(new TextEncoder().encode("x"));
                init?.signal?.addEventListener("abort", () => {
                  controller.close();
                });
              },
            }),
            { headers: { "Content-Type": "application/octet-stream" } },
          ),
        ),
      );
    await user.click(load());
    await waitFor(() => {
      expect(fetcher).toHaveBeenCalledTimes(4);
    });
    await user.click(screen.getByRole("button", { name: "Cancel download" }));
    expect(fetcher.mock.calls[3]?.[1]?.signal?.aborted).toBe(true);
    await user.click(history());
    expect(onPendingChange.mock.calls).toEqual([[true], [false]]);
    expect(fetcher).toHaveBeenCalledTimes(4);
    expect(onFiles).not.toHaveBeenCalled();
  });

  it.each([
    {
      status: 409,
      message:
        /journal.*update the node.*SQLite backup.*turn off chat history/u,
    },
    { status: 413, message: /128 MiB.*64 MiB.*8 GiB.*update/u },
    { status: 422, message: /Hermes database.*intact state.db/u },
    { status: 503, message: /connected.*restart.*without chat history/u },
  ])(
    "explains a failed manifest ($status) without showing server details",
    async ({ status, message }) => {
      const { fetcher, user, onFiles } = await chooseNode();
      const failure = new Response("private details", { status });
      fetcher.mockResolvedValueOnce(failure);
      await user.click(history());
      await user.click(load());
      const problem = await screen.findByRole("alert");
      expect(problem).toHaveTextContent(message);
      expect(problem).not.toHaveTextContent("private details");
      expect(load()).toBeEnabled();
      expect(onFiles).not.toHaveBeenCalled();
    },
  );

  it("asks for a new preview on expiry without falling back to a raw read", async () => {
    const { fetcher, user, onFiles } = await chooseNode();
    const files = [{ path: "state.db", size: 3, snapshot }];
    fetcher
      .mockResolvedValueOnce(Response.json({ files }))
      .mockResolvedValueOnce(new Response("private details", { status: 410 }));
    await user.click(history());
    await user.click(load());
    const problem = await screen.findByRole("alert");
    expect(problem).toHaveTextContent(/expired.*Load from node/u);
    expect(problem).not.toHaveTextContent("private details");
    expect(fetcher).toHaveBeenCalledTimes(4);
    expect(load()).toBeEnabled();
    expect(onFiles).not.toHaveBeenCalled();
  });

  it.each([
    { folders: ["", ""] },
    { folders: ["a/b/c"] },
    { folders: ["../home"] },
    { folders: ["a/.ssh"] },
    { folders: [".HERMES"] },
    { folders: ["Exports/.openclaw"] },
    { folders: [".openmanus/app"] },
    { folders: ["AUTH/export"] },
    { folders: ["config"] },
    { folders: ["device/COM1.txt"] },
    { folders: ["x".repeat(256)] },
    { folders: ["x", false] },
    { folders: Array.from({ length: 129 }, (_, i) => String(i)) },
    { folders: [""], truncated: "false" },
    { folders: [""], files: [] },
    { folders: [maus] },
    { folders: [maus], names: {} },
    { folders: [maus], names: [["Pip"]] },
    { folders: [maus], names: { [maus]: "" } },
    { folders: [maus], names: { [maus]: 1 } },
    { folders: [maus], names: { [maus]: "Pip\n" } },
    { folders: [maus], names: { [maus]: "é".repeat(101) } },
    { folders: [maus], names: { [maus]: "Pip", [otherMaus]: "Pip" } },
    { folders: [maus, ".hermes"], names: { [maus]: "Pip", ".hermes": "Pip" } },
    { folders: [maus], names: { [maus]: "Pip" }, files: [] },
    { folders: [".openmausbot"], names: { ".openmausbot": "Pip" } },
  ])(
    "refuses invalid discovery metadata before a file request (#$#)",
    async (entry) => {
      const fetcher = vi
        .fn<typeof fetch>()
        .mockResolvedValueOnce(Response.json({ truncated: false, ...entry }));
      vi.stubGlobal("fetch", fetcher);
      await expect(
        discoverNodeBots("device", 1, new AbortController().signal),
      ).rejects.toThrow();
      expect(fetcher).toHaveBeenCalledOnce();
    },
  );

  it.each([
    "../home",
    "a//b",
    "C:\\profile",
    "/root",
    "a/./b",
    "a/.ssh",
    ".hermes/other",
    "team/.openmanus",
    ".openclaw/.hermes",
    ".openmausbot",
    `${maus}/memory`,
    ".openmausbot/../fake",
    `Exports/${maus}`,
    `.openmausbot/${"a".repeat(129)}`,
  ])('rejects folder "%s" before contacting the node', async (folder) => {
    const fetcher = vi.fn<typeof fetch>();
    vi.stubGlobal("fetch", fetcher);
    await expect(
      loadNodeFiles("device", 1, folder, false, new AbortController().signal),
    ).rejects.toThrow();
    expect(fetcher).not.toHaveBeenCalled();
  });

  it.each([
    { path: "../SOUL.md" },
    { path: "profiles/other/SOUL.md" },
    { path: "skills/../SKILL.md" },
    { path: "skills/.private/SKILL.md" },
    { path: "skills/.openmanus/SKILL.md" },
    { path: "USER.md" },
    { path: "sessions/auth.json" },
    { path: "config.json" },
    { path: "agents/main/sessions/chat.jsonl" },
    { path: "state.db" },
    { path: "state.db", snapshot },
    { path: "MEMORY.md", size: -1 },
    { path: "SOUL.md" },
    { path: "MEMORY.md", size: 10 * 1024 * 1024 + 1 },
  ])(
    "rejects an invalid or unapproved manifest entry before any transfer: $path",
    async (entry) => {
      const fetcher = vi.fn<typeof fetch>().mockResolvedValueOnce(
        Response.json({
          files: [
            { path: "SOUL.md", size: 1 },
            { size: 1, ...entry },
          ],
        }),
      );
      vi.stubGlobal("fetch", fetcher);
      await expect(
        loadNodeFiles("device", 1, "", false, new AbortController().signal),
      ).rejects.toThrow();
      expect(fetcher).toHaveBeenCalledOnce();
    },
  );

  it.each([
    `skills/${"a/".repeat(30)}SKILL.md`,
    `skills/${`${"a".repeat(250)}/`.repeat(4)}SKILL.md`,
  ])("counts the hidden folder toward path limits (#$#)", async (path) => {
    const fetcher = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(Response.json({ files: [{ path, size: 1 }] }));
    vi.stubGlobal("fetch", fetcher);
    const { signal } = new AbortController();
    await expect(
      loadNodeFiles("device", 1, ".hermes", false, signal),
    ).rejects.toThrow();
    expect(fetcher).toHaveBeenCalledOnce();
  });

  it.each([
    { snapshot: null },
    { snapshot: 123 },
    { snapshot: "" },
    { snapshot: snapshot.slice(1) },
    { snapshot: `${snapshot}a` },
    { snapshot: snapshot.toUpperCase() },
    { snapshot: "g".repeat(32) },
    { snapshot: `${snapshot}\n` },
    { snapshot, path: "MEMORY.md" },
    { snapshot, path: "history.json" },
    { snapshot, size: 64 * 1024 * 1024 + 1 },
  ])("rejects an unsafe preview before downloading (#$#)", async (entry) => {
    const files = [
      { path: "SOUL.md", size: 1 },
      { path: "state.db", size: 1, ...entry },
    ];
    const fetcher = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(Response.json({ files }));
    vi.stubGlobal("fetch", fetcher);
    await expect(
      loadNodeFiles("device", 1, "", true, new AbortController().signal),
    ).rejects.toThrow();
    expect(fetcher).toHaveBeenCalledOnce();
  });

  it("checks the aggregate size before downloading even with history consent", async () => {
    const files = Array.from({ length: 13 }, (_, index) => ({
      path: `sessions/${String(index)}.json`,
      size: 10 * 1024 * 1024,
    }));
    const fetcher = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(Response.json({ files }));
    vi.stubGlobal("fetch", fetcher);
    await expect(
      loadNodeFiles("device", 1, "", true, new AbortController().signal),
    ).rejects.toMatchObject({ status: 413 });
    expect(fetcher).toHaveBeenCalledOnce();
  });

  it.each(["x", "xxx"])(
    "refuses changed file sizes without a Content-Length header (%s)",
    async (body) => {
      const fetcher = vi
        .fn<typeof fetch>()
        .mockResolvedValueOnce(
          Response.json({ files: [{ path: "SOUL.md", size: 2 }] }),
        )
        .mockResolvedValueOnce(binary(body));
      vi.stubGlobal("fetch", fetcher);
      await expect(
        loadNodeFiles("device", 1, "", false, new AbortController().signal),
      ).rejects.toThrow();
      expect(fetcher).toHaveBeenCalledTimes(2);
    },
  );
});
