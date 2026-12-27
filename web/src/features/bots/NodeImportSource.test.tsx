import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { pickOption } from "../../test/select";
import { NodeImportSource } from "./NodeImportSource";
import { loadNodeFiles } from "./nodeImport";

function binary(body: string) {
  return new Response(body, {
    headers: { "Content-Type": "application/octet-stream" },
  });
}

async function chooseNode() {
  const fetcher = vi.fn<typeof fetch>();
  vi.stubGlobal("fetch", fetcher);
  const onFiles = vi.fn<(files: readonly File[]) => void>();
  const onPendingChange = vi.fn<(pending: boolean) => void>();
  const user = userEvent.setup();
  render(
    <NodeImportSource
      engineKey="device"
      onFiles={onFiles}
      onPendingChange={onPendingChange}
    />,
  );
  expect(fetcher).not.toHaveBeenCalled();
  fetcher.mockResolvedValueOnce(
    Response.json([
      { id: 1, name: "Offline", online: false, scopes: 2, effective: 2 },
      { id: 2, name: "Restricted", online: true, scopes: 2, effective: 0 },
      { id: 3, name: "Desk", online: true, scopes: 3, effective: 2 },
    ]),
  );
  await user.click(screen.getByRole("button", { name: "From node" }));
  const select = await screen.findByRole("combobox", { name: "Node" });
  await user.click(select);
  expect(
    screen.queryByRole("option", { name: "Offline" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("option", { name: "Restricted" }),
  ).not.toBeInTheDocument();
  await pickOption(user, select, "Desk");
  return { fetcher, onFiles, onPendingChange, user };
}

const load = () => screen.getByRole("button", { name: "Load from node" });

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("node import", () => {
  it("loads only on request, passes relative files to review, and scopes history consent to one folder", async () => {
    const { fetcher, user, onFiles } = await chooseNode();
    const history = screen.getByRole("checkbox", {
      name: "Include chat history",
    });
    expect(history).not.toBeChecked();
    await user.click(history);
    await user.type(
      screen.getByRole("textbox", { name: "Folder on node" }),
      "Exports",
    );
    expect(history).not.toBeChecked();
    await user.click(history);
    expect(fetcher).toHaveBeenCalledTimes(1);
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
      { folder: "Exports", history: true },
      { folder: "Exports", history: true, path },
    ]);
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
      expect(fetcher).toHaveBeenCalledTimes(3);
    });
    await user.click(screen.getByRole("button", { name: "Cancel download" }));
    expect(fetcher.mock.calls[2]?.[1]?.signal?.aborted).toBe(true);
    await user.click(
      screen.getByRole("checkbox", { name: "Include chat history" }),
    );
    expect(onPendingChange.mock.calls).toEqual([[true], [false]]);
    expect(fetcher).toHaveBeenCalledTimes(3);
    expect(onFiles).not.toHaveBeenCalled();
  });

  it("recovers from an unavailable node without showing server details", async () => {
    const { fetcher, user, onFiles } = await chooseNode();
    fetcher.mockResolvedValueOnce(
      new Response("private details", { status: 503 }),
    );
    await user.click(load());
    const problem = await screen.findByRole("alert");
    expect(problem).toHaveTextContent("connected");
    expect(problem).not.toHaveTextContent("private details");
    expect(load()).toBeEnabled();
    expect(onFiles).not.toHaveBeenCalled();
  });

  it.each(["../home", "a//b", "C:\\profile", "/root", "a/./b", "a/.ssh"])(
    'rejects folder "%s" before contacting the node',
    async (folder) => {
      const fetcher = vi.fn<typeof fetch>();
      vi.stubGlobal("fetch", fetcher);
      await expect(
        loadNodeFiles("device", 1, folder, false, new AbortController().signal),
      ).rejects.toThrow();
      expect(fetcher).not.toHaveBeenCalled();
    },
  );

  it.each([
    { path: "../SOUL.md" },
    { path: "profiles/other/SOUL.md" },
    { path: "skills/../SKILL.md" },
    { path: "skills/.private/SKILL.md" },
    { path: "USER.md" },
    { path: "sessions/auth.json" },
    { path: "config.json" },
    { path: "agents/main/sessions/chat.jsonl" },
    { path: "state.db" },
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
