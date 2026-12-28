import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { useState, type ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { openOptions, pickOption } from "../../test/select";
import { Button } from "../../ui";
import type { Account } from "../ai/api";
import { CreateBotPage } from "./CreateBotPage";
import * as desktop from "./desktopImport";
import * as drops from "./droppedImport";

/** Not a real key. */
const KEY = "fake-device-key-for-new-bot-tests";

const WORK: Account = {
  id: 3,
  provider: "codex",
  label: "Work",
  status: "signed_in",
  lastCheck: 1,
  accountLabel: null,
};
const HOME: Account = { ...WORK, id: 4, provider: "claude", label: "Home" };
const OLD: Account = { ...WORK, id: 5, label: "Old", status: "signed_out" };

/** The made-up models each account's CLI reports: ID and label. */
let catalogs: Record<number, readonly (readonly [string, string])[]>;
/** Model requests, in order. */
let asked: { account_id: number; refresh?: boolean }[];

beforeEach(() => {
  catalogs = {
    3: [
      ["fake-alpha", "Fake Alpha"],
      ["fake-beta", "Fake Beta"],
    ],
    4: [["fake-dawn", "Fake Dawn"]],
  };
  asked = [];
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (path === "/api/nodes") return Promise.resolve(Response.json([]));
    if (path !== "/api/ai/models" || typeof init.body !== "string") {
      return Promise.reject(new TypeError("offline"));
    }
    const request = JSON.parse(init.body) as (typeof asked)[number];
    const { account_id: id } = request;
    asked.push(request);
    const models = (catalogs[id] ?? []).map(([model, label]) => ({
      id: model,
      label,
      efforts: [],
      fast: false,
      default: false,
    }));
    return Promise.resolve(
      new Response(JSON.stringify({ models }), {
        headers: { "Content-Type": "application/json" },
      }),
    );
  });
});

type OnCreate = ComponentProps<typeof CreateBotPage>["onCreate"];

function Host({
  accounts,
  onCreate,
  onDone,
}: {
  readonly accounts: Account[];
  readonly onCreate: OnCreate;
  readonly onDone: () => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <main>
      {open ? (
        <CreateBotPage
          engineKey={KEY}
          ai={{
            state: { accounts, bots: [] },
            reload: () => Promise.resolve(),
            applyBot: vi.fn(),
          }}
          onCreate={onCreate}
          disabled={false}
          onCancel={() => {
            setOpen(false);
          }}
          onDone={() => {
            onDone();
            setOpen(false);
          }}
        />
      ) : (
        <Button
          onClick={() => {
            setOpen(true);
          }}
        >
          New bot
        </Button>
      )}
    </main>
  );
}

function show(accounts: Account[]) {
  const onCreate = vi.fn<OnCreate>();
  const onDone = vi.fn<() => void>();
  const view = (now: Account[]) => (
    <Host accounts={now} onCreate={onCreate} onDone={onDone} />
  );
  const { rerender, unmount } = render(view(accounts));
  return {
    onCreate,
    onDone,
    unmount,
    /** The accounts as a later load finds them. */
    update: (now: Account[]) => {
      rerender(view(now));
    },
  };
}

const botName = () => screen.getByRole("textbox", { name: "Bot name" });
const heading = (name: string) =>
  screen.getByRole("heading", { level: 1, name });

async function open(user: UserEvent) {
  await user.click(screen.getByRole("button", { name: "New bot" }));
  await user.type(botName(), "Scout");
}

const sourcePicker = () => screen.getByRole("combobox", { name: "Source" });
const dropZone = () =>
  screen.getByRole("group", { name: "Drop files or folders here" });

function dropFiles(...files: File[]) {
  const dataTransfer = { types: ["Files"], items: [], files };
  expect(fireEvent.dragOver(dropZone(), { dataTransfer })).toBe(false);
  expect(fireEvent.drop(dropZone(), { dataTransfer })).toBe(false);
}

const importBot = (user: UserEvent) =>
  user.click(screen.getByRole("button", { name: /Import a bot/iu }));
const addMore = (user: UserEvent) =>
  user.click(screen.getByRole("button", { name: "Add more" }));

async function startImport(user: UserEvent) {
  await open(user);
  await importBot(user);
  await pickOption(user, sourcePicker(), "Local");
}

async function openEditor(user: UserEvent, source: string, label: string) {
  const row = within(await screen.findByRole("group", { name: source }));
  await user.click(row.getByRole("button", { name: "Review" }));
  return row.getByRole("textbox", { name: label });
}

function folderFile(path: string, text: string) {
  const file = new File([text], path.slice(path.lastIndexOf("/") + 1));
  Object.defineProperty(file, "webkitRelativePath", { value: path });
  return file;
}

function nodeWithBots(folders = ["Exports/Scout"]) {
  return vi
    .fn<typeof fetch>()
    .mockResolvedValueOnce(
      Response.json([
        { id: 3, name: "Desk", online: true, scopes: 2, effective: 2 },
      ]),
    )
    .mockResolvedValueOnce(Response.json({ folders, truncated: false }));
}

function delayRead(file: File) {
  const stream = new TransformStream<Uint8Array>();
  const read = new Response(stream.readable).arrayBuffer();
  vi.spyOn(file, "arrayBuffer").mockReturnValueOnce(read);
  return async () => {
    const writer = stream.writable.getWriter();
    await writer.write(new TextEncoder().encode("Private"));
    await writer.close();
    await read;
  };
}

const review = () =>
  screen.getByRole("checkbox", {
    name: "I reviewed and trust the selected content",
  });
const apply = () => screen.getByRole("button", { name: "Use selection" });
const submit = () => screen.getByRole("button", { name: "Create bot" });
const account = () => screen.getByRole("combobox", { name: "AI account" });
const model = () => screen.getByRole("combobox", { name: "Model" });
const refresh = () => screen.getByRole("button", { name: "Refresh models" });
const customId = () => screen.getByRole("textbox", { name: "Custom model ID" });
const create = (user: UserEvent) => user.click(submit());

async function createWithSelection(user: UserEvent) {
  await user.click(apply());
  await create(user);
}

/** The options `trigger` offers, as they read; closes its list again. */
async function offered(user: UserEvent, trigger: HTMLElement) {
  const options = await openOptions(user, trigger);
  const labels = options.map((option) => option.textContent);
  await user.keyboard("{Escape}");
  return labels;
}

const claw = { id: "openclaw", label: "OpenClaw" };
const hermes = { id: "hermes", label: "Hermes" };
const detected = () => screen.getByRole("combobox", { name: "Detected bot" });
const loadBot = () => screen.getByRole("button", { name: "Load bot" });
const includeHistory = () =>
  screen.getByRole("checkbox", { name: "Include chat history" });

function onDesktop(...bots: desktop.DesktopBot[]) {
  vi.spyOn(desktop, "hasDesktopImport").mockReturnValue(true);
  const discover = vi
    .spyOn(desktop, "discoverDesktopBots")
    .mockResolvedValue(bots);
  const load = vi.spyOn(desktop, "loadDesktopBot");
  return { discover, load };
}

describe("CreateBotPage", () => {
  it("creates a bot by name alone without a signed-in account", async () => {
    const user = userEvent.setup();
    const { onCreate, onDone } = show([OLD]);

    await open(user);
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined);
    expect(onDone).toHaveBeenCalledOnce();
    expect(
      screen.queryByRole("region", { name: "New bot" }),
    ).not.toBeInTheDocument();
  });

  it("keeps focus on the current page step and lets Escape close the source menu first", async () => {
    const user = userEvent.setup();
    const { onCreate, onDone } = show([WORK]);
    await user.click(screen.getByRole("button", { name: "New bot" }));
    const page = within(screen.getByRole("main")).getByRole("region", {
      name: "New bot",
    });
    expect(page).toContainElement(heading("New bot"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(botName()).toHaveFocus();
    await user.keyboard("Scout");
    expect(account()).toBeVisible();
    expect(
      screen.queryByRole("combobox", { name: "Source" }),
    ).not.toBeInTheDocument();

    await importBot(user);
    expect(heading("Import a bot")).toHaveFocus();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("textbox", { name: "Bot name" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("combobox", { name: "AI account" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Create bot" }),
    ).not.toBeInTheDocument();
    expect(apply()).toBeDisabled();
    await openOptions(user, sourcePicker());
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(sourcePicker()).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(heading("New bot")).toHaveFocus();
    expect(botName()).toHaveValue("Scout");
    expect(
      screen.queryByRole("combobox", { name: "Source" }),
    ).not.toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "New bot" })).toBeVisible();
    expect(onCreate).not.toHaveBeenCalled();
    expect(onDone).not.toHaveBeenCalled();
  });

  it("keeps edited imports pending after Back even when trusted, until explicitly applied", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    await startImport(user);
    await user.upload(
      screen.getByLabelText("Choose files"),
      new File(["Listen."], "SOUL.md"),
    );
    const text = await openEditor(user, "SOUL.md", "Personality");
    await user.click(review());
    await user.click(apply());
    expect(heading("New bot")).toHaveFocus();
    expect(
      screen.queryByRole("textbox", { name: "Personality" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    expect(submit()).toBeEnabled();
    expect(onCreate).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Edit import" }));
    expect(heading("Import a bot")).toHaveFocus();
    expect(review()).toBeChecked();
    expect(text).toBeVisible();
    await user.type(text, " Then ask.");
    expect(review()).not.toBeChecked();
    expect(apply()).toBeDisabled();
    await user.click(review());
    await user.click(screen.getByRole("button", { name: "Back to setup" }));
    expect(heading("New bot")).toHaveFocus();
    expect(submit()).toBeDisabled();
    await user.click(botName());
    await user.keyboard("{Enter}");
    expect(onCreate).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Edit import" }));
    expect(text).toHaveValue("Listen. Then ask.");
    expect(review()).toBeChecked();
    await createWithSelection(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
      soul: "Listen. Then ask.",
    });
  });

  it("discards the draft and its source, even if a pending file finishes after removal", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    await startImport(user);
    const slow = new File(["Private"], "MEMORY.md");
    const finish = delayRead(slow);
    await user.upload(screen.getByLabelText("Choose files"), slow);
    expect(screen.getByText("Reading files…")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Back to setup" }));
    expect(submit()).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Remove import" }));
    expect(submit()).toBeEnabled();
    await importBot(user);
    await act(finish);
    expect(sourcePicker()).toHaveTextContent("Choose a source");
    expect(
      screen.queryByRole("checkbox", { name: "Include memory" }),
    ).not.toBeInTheDocument();
    expect(apply()).toBeDisabled();
    await pickOption(user, sourcePicker(), "Local");
    await user.upload(
      screen.getByLabelText("Choose files"),
      new File(["Local"], "SOUL.md"),
    );
    await screen.findByRole("checkbox", { name: "Include personality" });
    await user.click(review());
    await user.click(apply());
    await user.click(screen.getByRole("button", { name: "Remove import" }));
    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined);
  });

  it("does not report a late success after leaving the page", async () => {
    const user = userEvent.setup();
    const { onCreate, onDone, unmount } = show([]);
    const stream = new TransformStream<Uint8Array>();
    const result = new Response(stream.readable).text().then(() => null);
    onCreate.mockReturnValueOnce(result);
    await open(user);
    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined);
    unmount();
    await act(async () => {
      await stream.writable.close();
      await result;
    });
    expect(onDone).not.toHaveBeenCalled();
  });

  it("discovers desktop bots without a file dialog and reviews local history before creation", async () => {
    const user = userEvent.setup();
    const { load } = onDesktop(hermes, claw);
    const at = 1_700_000_000_123;
    load.mockResolvedValue([
      folderFile("workspace/SOUL.md", "Be kind."),
      folderFile("workspace/memory/2026-12-26.md", "Diary"),
      folderFile(
        "exports/history.json",
        JSON.stringify({
          title: "Hello",
          messages: [{ role: "user", content: "Hi", timestamp: at }],
        }),
      ),
    ]);
    const { onCreate } = show([]);
    await open(user);
    await importBot(user);
    const folder = vi.spyOn(screen.getByLabelText("Choose folder"), "click");
    const files = vi.spyOn(screen.getByLabelText("Choose files"), "click");
    await pickOption(user, sourcePicker(), "Local");
    expect(folder).not.toHaveBeenCalled();
    expect(files).not.toHaveBeenCalled();
    expect(loadBot()).toBeDisabled();
    await pickOption(user, detected(), "Hermes");
    expect(includeHistory()).toHaveAccessibleDescription(
      /stay on this device.*entire Hermes state.db.*smaller copy/u,
    );
    await user.click(includeHistory());
    await pickOption(user, detected(), "OpenClaw");
    expect(includeHistory()).not.toBeChecked();
    expect(load).not.toHaveBeenCalled();
    await user.click(includeHistory());
    await user.click(loadBot());
    expect(load).toHaveBeenCalledExactlyOnceWith(claw, true);
    const chat = await screen.findByRole("checkbox", {
      name: "Include chat: Hello",
    });
    const note = screen.getByRole("checkbox", {
      name: "Include note: 2026-12-26",
    });
    expect(chat).not.toBeChecked();
    expect(note).not.toBeChecked();
    await user.click(chat);
    await user.click(note);
    expect(apply()).toBeDisabled();
    await user.click(review());
    await createWithSelection(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
      soul: "Be kind.",
      notes: [{ title: "2026-12-26", content: "Diary" }],
      chats: [
        {
          title: "Hello",
          messages: [{ role: "user", text: "Hi", created_at_ms: at }],
        },
      ],
    });
  });

  it("explains how to restore chats and add a missing profile without losing history", async () => {
    const user = userEvent.setup();
    const { load } = onDesktop(hermes);
    load.mockResolvedValue([
      folderFile(
        "sessions/history.json",
        JSON.stringify({
          title: "Hello",
          messages: [{ role: "user", content: "Hi" }],
        }),
      ),
    ]);
    show([]);
    await startImport(user);
    await user.click(includeHistory());
    await user.click(loadBot());
    const chat = await screen.findByRole("checkbox", {
      name: "Include chat: Hello",
    });
    const chatNotice = screen.getByText(/starts archived/u);
    expect(chatNotice).toHaveTextContent("Settings → Archived chats → Restore");
    expect(chatNotice).toHaveTextContent(
      /Even while a chat is archived, this bot may automatically use relevant messages from it in other private chats/u,
    );
    expect(
      screen.getByText(/Chat history doesn’t fill in SOUL or MEMORY/u),
    ).toBeVisible();
    expect(screen.getByText(/No profile files loaded/u)).toHaveTextContent(
      /SOUL\.md or MEMORY\.md.*Local → Choose files.*Can’t find your bot/u,
    );
    await user.click(chat);
    await addMore(user);
    expect(includeHistory()).toBeChecked();
    await user.click(
      screen.getByRole("button", { name: "Can't find your bot?" }),
    );
    await user.upload(
      screen.getByLabelText("Choose files"),
      new File(["Listen first."], "SOUL.md"),
    );
    expect(
      await screen.findByRole("checkbox", { name: "Include personality" }),
    ).toBeChecked();
    expect(
      screen.queryByText(/No profile files loaded/u),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("checkbox", { name: "Include chat: Hello" }),
    ).toBeChecked();
  });

  it("offers manual picks after empty or failed search and retries without opting into history", async () => {
    const user = userEvent.setup();
    const { discover, load } = onDesktop(hermes);
    discover
      .mockResolvedValueOnce([])
      .mockRejectedValueOnce(new Error("private"));
    load.mockResolvedValueOnce([]).mockRejectedValueOnce("cancelled");
    show([]);
    await startImport(user);
    const retry = () => screen.getByRole("button", { name: "Search again" });
    expect(screen.getByText(/No local bots found/u)).toBeVisible();
    await user.click(retry());
    expect(screen.getByText(/Could not search this computer/u)).toBeVisible();
    expect(screen.getByRole("button", { name: "Choose folder" })).toBeVisible();
    await user.click(retry());
    expect(detected()).toHaveTextContent("Hermes");
    expect(includeHistory()).not.toBeChecked();
    await user.click(loadBot());
    expect(load).toHaveBeenCalledExactlyOnceWith(hermes, false);
    expect(screen.getByText(/Turn on Include chat history/u)).toBeVisible();
    await user.click(includeHistory());
    await user.click(loadBot());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Can't find your bot?" }),
    );
    await user.upload(
      screen.getByLabelText("Choose files"),
      new File(["Manual"], "SOUL.md"),
    );
    expect(await openEditor(user, "SOUL.md", "Personality")).toHaveValue(
      "Manual",
    );
  });

  it("invalidates consent and ignores a desktop load after switching to a node", async () => {
    const user = userEvent.setup();
    const { load } = onDesktop(claw);
    const stale = new File(["Private"], "MEMORY.md");
    const read = vi.spyOn(stale, "arrayBuffer");
    const stream = new TransformStream<Uint8Array>();
    const wait = new Response(stream.readable).text();
    load
      .mockResolvedValueOnce([new File(["Current"], "SOUL.md")])
      .mockImplementationOnce(async () => {
        await wait;
        return [stale];
      });
    show([]);
    vi.stubGlobal("fetch", nodeWithBots());
    await startImport(user);
    await user.click(loadBot());
    expect(await openEditor(user, "SOUL.md", "Personality")).toHaveValue(
      "Current",
    );
    await user.click(review());
    expect(apply()).toBeEnabled();
    await addMore(user);
    await user.click(loadBot());
    expect(review()).toBeDisabled();
    expect(apply()).toBeDisabled();
    await pickOption(user, sourcePicker(), "Node · Desk");
    expect(
      await screen.findByRole("button", { name: "Load from node" }),
    ).toBeEnabled();
    await act(async () => {
      await stream.writable.close();
      await wait;
    });
    expect(read).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("checkbox", { name: "Include memory" }),
    ).not.toBeInTheDocument();
    expect(review()).not.toBeChecked();
    expect(review()).toBeEnabled();
  });

  it.each(["pointer", "keyboard"])(
    "opens neither picker when Local is selected by %s, only on explicit request",
    async (input) => {
      const user = userEvent.setup();
      show([]);
      await open(user);
      await importBot(user);
      const folder = vi.spyOn(screen.getByLabelText("Choose folder"), "click");
      const files = vi.spyOn(screen.getByLabelText("Choose files"), "click");
      if (input === "keyboard") {
        sourcePicker().focus();
        await user.keyboard("{Enter}{End}{Enter}");
      } else {
        await pickOption(user, sourcePicker(), "Local");
      }
      expect(dropZone()).toBeVisible();
      expect(folder).not.toHaveBeenCalled();
      expect(files).not.toHaveBeenCalled();
      await user.click(screen.getByRole("button", { name: "Choose files" }));
      expect(files).toHaveBeenCalledOnce();
      expect(folder).not.toHaveBeenCalled();
      await user.click(screen.getByRole("button", { name: "Choose folder" }));
      expect(folder).toHaveBeenCalledOnce();
      expect(files).toHaveBeenCalledOnce();
    },
  );

  it("reviews dropped files locally and requires fresh consent after each drop", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    await startImport(user);
    const requests = vi.spyOn(globalThis, "fetch");
    dropFiles(new File(["Hello"], "SOUL.md"));
    expect(await openEditor(user, "SOUL.md", "Personality")).toHaveValue(
      "Hello",
    );
    expect(
      screen.queryByRole("combobox", { name: "Source" }),
    ).not.toBeInTheDocument();
    await user.click(review());
    expect(apply()).toBeEnabled();

    await addMore(user);
    expect(sourcePicker()).toHaveTextContent("Local");
    expect(review()).toBeChecked();
    dropFiles(new File(["Remember"], "MEMORY.md"));
    expect(apply()).toBeDisabled();
    expect(await openEditor(user, "MEMORY.md", "Memory")).toHaveValue(
      "Remember",
    );
    expect(review()).not.toBeChecked();
    expect(requests).not.toHaveBeenCalled();
    await user.click(review());
    await createWithSelection(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
      soul: "Hello",
      memory: "Remember",
    });
  });

  it("keeps the source open if adding files yielded only a warning", async () => {
    const user = userEvent.setup();
    show([]);
    await startImport(user);
    dropFiles(new File(["Hello"], "SOUL.md"));
    await screen.findByRole("checkbox", { name: "Include personality" });
    await addMore(user);
    dropFiles(new File(["ignored"], "config.yaml"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "No matching files",
    );
    expect(dropZone()).toBeVisible();
    expect(
      screen.getByRole("checkbox", { name: "Include personality" }),
    ).toBeChecked();
    await user.click(screen.getByRole("button", { name: "Clear selection" }));
    expect(sourcePicker()).toHaveTextContent("Choose a source");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("checkbox", { name: "Include personality" }),
    ).not.toBeInTheDocument();
    expect(apply()).toBeDisabled();
  });

  it("reports an unreadable drop safely and ignores an earlier drop after retrying detection", async () => {
    const user = userEvent.setup();
    const { discover } = onDesktop(claw);
    discover.mockResolvedValueOnce([]);
    show([]);
    await startImport(user);
    const stream = new TransformStream<Uint8Array>();
    const wait = new Response(stream.readable).text();
    const stale = new File(["Private"], "SOUL.md");
    const read = vi.spyOn(stale, "arrayBuffer");
    vi.spyOn(drops, "droppedImportFiles")
      .mockRejectedValueOnce(new Error("private path"))
      .mockImplementationOnce(async () => {
        await wait;
        return [stale];
      });
    dropFiles(stale);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not read that drop. Choose files instead.",
    );
    dropFiles(stale);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Search again" }));
    expect(detected()).toHaveTextContent("OpenClaw");
    await act(async () => {
      await stream.writable.close();
      await wait;
    });
    expect(read).not.toHaveBeenCalled();
    expect(apply()).toBeDisabled();
  });

  it.each(["picked", "dropped"])(
    "reads only the chosen bot when a %s export contains multiple folders",
    async (method) => {
      const user = userEvent.setup();
      const { onCreate } = show([]);
      await startImport(user);
      const other = folderFile("Exports/Old/Scout/MEMORY.md", "Private");
      const chosen = folderFile("Exports/New/Scout/SOUL.md", "Current");
      const readOther = vi.spyOn(other, "arrayBuffer");
      const readChosen = vi.spyOn(chosen, "arrayBuffer");
      if (method === "picked") {
        await user.upload(screen.getByLabelText("Choose folder"), [
          other,
          chosen,
        ]);
      } else {
        dropFiles(other, chosen);
      }
      expect(
        await screen.findByRole("button", { name: "Exports/Old/Scout" }),
      ).toBeVisible();
      expect(readOther).not.toHaveBeenCalled();
      expect(readChosen).not.toHaveBeenCalled();
      expect(apply()).toBeDisabled();
      await user.click(
        screen.getByRole("button", { name: "Exports/New/Scout" }),
      );
      expect(
        await openEditor(user, "Scout/SOUL.md", "Personality"),
      ).toHaveValue("Current");
      expect(readOther).not.toHaveBeenCalled();
      await user.click(review());
      await createWithSelection(user);
      expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
        soul: "Current",
      });
    },
  );

  it("reviews a folder locally and imports only the selected, edited text", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([WORK]);
    await open(user);
    await pickOption(user, account(), "Work (Codex)");
    await pickOption(user, model(), "Fake Beta");
    await importBot(user);
    await pickOption(user, sourcePicker(), "Local");
    const requests = vi.spyOn(globalThis, "fetch");
    expect(apply()).toBeDisabled();
    await user.upload(screen.getByLabelText("Choose folder"), [
      folderFile("hermes/SOUL.md", "Be brief."),
      folderFile("hermes/memories/MEMORY.md", "Keep this local."),
      folderFile("hermes/memories/USER.md", "Shared profile"),
      folderFile("hermes/config.yaml", "ignored: true"),
      folderFile(
        "hermes/skills/maps/SKILL.md",
        "---\nname: maps\ndescription: Map a route\n---\nUse roads.",
      ),
    ]);

    expect(
      await screen.findByRole("heading", { name: "Profile selected: 2 of 2" }),
    ).toBeVisible();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(
      await openEditor(user, "hermes/memories/MEMORY.md", "Memory"),
    ).toHaveValue("Keep this local.");
    expect(await openEditor(user, "hermes/SOUL.md", "Personality")).toHaveValue(
      "Be brief.",
    );
    expect(
      screen.queryByRole("textbox", { name: "Memory" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Hide" }));
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    const skill = await openEditor(
      user,
      "hermes/skills/maps/SKILL.md",
      "Skill content",
    );
    expect(skill).toHaveValue("Use roads.");
    expect(apply()).toBeDisabled();
    await user.click(review());
    expect(apply()).toBeEnabled();
    await user.click(screen.getByRole("checkbox", { name: "Include memory" }));
    expect(
      screen.getByRole("heading", { name: "Profile selected: 1 of 2" }),
    ).toBeVisible();
    expect(review()).not.toBeChecked();
    expect(apply()).toBeDisabled();
    await user.click(review());
    await user.clear(skill);
    await user.type(skill, "Use trails.");
    expect(review()).not.toBeChecked();
    expect(apply()).toBeDisabled();
    await user.click(review());
    await user.click(apply());
    expect(botName()).toHaveValue("Scout");
    expect(account()).toHaveTextContent("Work (Codex)");
    expect(model()).toHaveTextContent("Fake Beta");
    expect(requests).not.toHaveBeenCalled();
    expect(onCreate).not.toHaveBeenCalled();

    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith(
      "Scout",
      { accountId: 3, model: "fake-beta" },
      {
        soul: "Be brief.",
        skills: [
          { title: "maps", summary: "Map a route", content: "Use trails." },
        ],
      },
    );
  });

  it("imports a 65,536-byte merged personality and memory and an 8,193-byte skill intact", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    await startImport(user);
    const identity = " 나";
    const soul = `${"가".repeat(21_843)}\n`;
    const memory = `${"기".repeat(21_845)} `;
    const content = ` ${"법".repeat(2730)}\n `;
    await user.upload(screen.getByLabelText("Choose folder"), [
      folderFile("workspace/SOUL.md", soul),
      folderFile("workspace/IDENTITY.md", identity),
      folderFile("workspace/MEMORY.md", memory),
      folderFile(
        "workspace/skills/maps/SKILL.md",
        `---\nname: maps\n---\n${content}`,
      ),
    ]);
    expect(await screen.findByText(/To enable this skill/u)).toHaveTextContent(
      /8,192 bytes or less/u,
    );
    await user.click(review());
    await createWithSelection(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
      soul: `${identity}\n\n${soul}`,
      memory,
      skills: [{ title: "maps", summary: "maps", content }],
    });
  });

  it("keeps an oversized skill editable and separates import from the enable limit", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    await startImport(user);
    const content = `${"법".repeat(21_845)}\n`;
    await user.upload(screen.getByLabelText("Choose files"), [
      new File([`${content}!`], "SKILL.md"),
    ]);
    expect(
      await screen.findByText(/Shorten the text to 65,536 bytes/u),
    ).toBeVisible();
    expect(review()).toBeDisabled();
    const skill = await openEditor(user, "SKILL.md", "Skill content");
    expect(skill).toHaveValue(`${content}!`);
    fireEvent.change(skill, { target: { value: `${"법".repeat(2730)}\n ` } });
    expect(screen.queryByText(/To enable this skill/u)).toBeNull();
    expect(review()).toBeEnabled();
    fireEvent.change(skill, { target: { value: content } });
    expect(screen.getByText(/To enable this skill/u)).toBeVisible();
    await user.click(review());
    await createWithSelection(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
      skills: [{ title: "Imported skill", summary: "Imported skill", content }],
    });
  });

  it("adds chats from another folder without losing OpenClaw edits or silently selecting history", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    await startImport(user);
    const picker = screen.getByLabelText("Choose folder");
    await user.upload(picker, [
      folderFile("workspace/SOUL.md", "Keep it simple."),
      folderFile("workspace/memory/2026-12-26.md", "Journal entry"),
    ]);
    const personality = await openEditor(
      user,
      "workspace/SOUL.md",
      "Personality",
    );
    await user.type(personality, " Be kind.");
    const note = screen.getByRole("checkbox", {
      name: "Include note: 2026-12-26",
    });
    expect(note).not.toBeChecked();
    await user.click(note);
    await user.type(
      await openEditor(user, "workspace/memory/2026-12-26.md", "Note title"),
      " Journal",
    );
    await user.click(review());
    expect(apply()).toBeEnabled();
    await addMore(user);

    const at = 1_700_000_000_123;
    const text = "  Hello\nthere  ";
    const data =
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    const source = "exports/history.json";
    await user.upload(
      picker,
      folderFile(
        source,
        JSON.stringify({
          title: "First talk",
          messages: [
            { role: "user", content: text, timestamp: at },
            {
              role: "assistant",
              content: [{ type: "image", mimeType: "image/png", data }],
              timestamp: at + 1,
            },
          ],
        }),
      ),
    );
    const chat = within(await screen.findByRole("group", { name: source }));
    const include = chat.getByRole("checkbox", {
      name: "Include chat: First talk",
    });
    expect(include).not.toBeChecked();
    expect(review()).not.toBeChecked();
    expect(apply()).toBeDisabled();
    expect(chat.getByText(/2 messages/u)).toBeVisible();
    await user.click(chat.getByRole("button", { name: "Review" }));
    const [first, second] = chat.getAllByRole("listitem");
    expect(first).toHaveTextContent("User");
    expect(first?.querySelector("time")).toHaveAttribute(
      "datetime",
      new Date(at).toISOString(),
    );
    expect(first?.querySelector("p")?.textContent).toBe(text);
    expect(second).toHaveTextContent("Assistant");
    expect(chat.getByRole("img")).toHaveAttribute(
      "src",
      `data:image/png;base64,${data}`,
    );
    await user.click(include);
    await user.click(review());
    const title = chat.getByRole("textbox", { name: "Chat title" });
    await user.clear(title);
    expect(review()).toBeDisabled();
    await user.type(title, "  Old chat  ");
    expect(review()).not.toBeChecked();
    await user.click(review());
    await createWithSelection(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
      soul: "Keep it simple. Be kind.",
      notes: [{ title: "2026-12-26 Journal", content: "Journal entry" }],
      chats: [
        {
          title: "Old chat",
          messages: [
            { role: "user", text, created_at_ms: at },
            {
              role: "assistant",
              text: "",
              images: [{ mime: "image/png", data }],
              created_at_ms: at + 1,
            },
          ],
        },
      ],
    });
  });

  it("pages long messages without splitting characters, and submits a chat alone while skipping an invalid one", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    await startImport(user);
    const messages = Array.from({ length: 11 }, (_, index) => ({
      role: index % 2 ? "assistant" : "user",
      content:
        index === 0
          ? `${"a".repeat(4095)}𐍈 end`
          : `Message ${String(index + 1)}`,
    }));
    await user.upload(screen.getByLabelText("Choose files"), [
      new File([JSON.stringify({ title: "Keep", messages })], "messages.json"),
      new File(
        [
          JSON.stringify({
            title: "Skip",
            messages: [{ role: "user", content: "Private" }],
          }),
        ],
        "history.json",
      ),
    ]);
    const all = await screen.findByRole("button", { name: "Select all chats" });
    expect(review()).toBeDisabled();
    await user.click(all);
    await user.click(review());
    await user.click(
      screen.getByRole("button", { name: "Deselect all chats" }),
    );
    expect(apply()).toBeDisabled();
    await user.click(all);
    const skip = within(screen.getByRole("group", { name: "history.json" }));
    await user.click(skip.getByRole("button", { name: "Review" }));
    await user.clear(skip.getByRole("textbox", { name: "Chat title" }));
    expect(review()).toBeDisabled();
    await user.click(skip.getByRole("checkbox"));
    const keep = within(screen.getByRole("group", { name: "messages.json" }));
    await user.click(keep.getByRole("button", { name: "Review" }));
    expect(keep.queryByText("Message 11")).not.toBeInTheDocument();
    await user.click(keep.getByRole("button", { name: "Next message part" }));
    expect(keep.getByText("𐍈 end")).toBeVisible();
    await user.click(keep.getByRole("button", { name: "Next messages" }));
    expect(keep.getByText("Message 11")).toBeVisible();
    await user.click(review());
    await createWithSelection(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
      chats: [
        {
          title: "Keep",
          messages: messages.map(({ role, content }) => ({
            role,
            text: content,
            created_at_ms: 0,
          })),
        },
      ],
    });
  });

  it("ignores a late file read after a newer choice has been reviewed", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    await startImport(user);
    const picker = screen.getByLabelText("Choose files");
    const slow = new File(["Private"], "MEMORY.md");
    const finish = delayRead(slow);
    await user.upload(picker, slow);
    await user.upload(picker, new File(["Current"], "SOUL.md"));
    expect(await openEditor(user, "SOUL.md", "Personality")).toHaveValue(
      "Current",
    );
    await user.click(review());
    await act(finish);
    expect(
      screen.queryByRole("checkbox", { name: "Include memory" }),
    ).not.toBeInTheDocument();
    await createWithSelection(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
      soul: "Current",
    });
  });

  it("ignores a local read that finishes after switching to a node", async () => {
    const user = userEvent.setup();
    show([]);
    vi.stubGlobal("fetch", nodeWithBots());
    await startImport(user);
    const slow = folderFile("Exports/Bot/SOUL.md", "Private");
    const finish = delayRead(slow);
    await user.upload(screen.getByLabelText("Choose folder"), slow);
    expect(screen.getByText("Reading files…")).toBeVisible();
    await pickOption(user, sourcePicker(), "Node · Desk");
    expect(
      await screen.findByRole("button", { name: "Load from node" }),
    ).toBeEnabled();
    await act(finish);
    expect(screen.queryByText("Reading files…")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("checkbox", { name: "Include personality" }),
    ).not.toBeInTheDocument();
    expect(apply()).toBeDisabled();
  });

  it("requires new consent when node files are added to a local selection", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    const fetcher = nodeWithBots(["Exports/Scout", "Exports/Helper"])
      .mockResolvedValueOnce(
        Response.json({ files: [{ path: "MEMORY.md", size: 4 }] }),
      )
      .mockResolvedValueOnce(
        new Response("Node", {
          headers: { "Content-Type": "application/octet-stream" },
        }),
      );
    vi.stubGlobal("fetch", fetcher);
    await startImport(user);
    await user.upload(
      screen.getByLabelText("Choose files"),
      new File(["Local"], "SOUL.md"),
    );
    await user.type(await openEditor(user, "SOUL.md", "Personality"), " edit");
    await user.click(review());
    await addMore(user);
    await pickOption(user, sourcePicker(), "Node · Desk");
    expect(apply()).toBeDisabled();
    const bots = await screen.findByRole("combobox", { name: "Detected bot" });
    await user.click(review());
    await pickOption(user, bots, "Helper");
    expect(onCreate).not.toHaveBeenCalled();
    expect(review()).not.toBeChecked();
    await user.click(review());
    await user.click(screen.getByRole("button", { name: "Load from node" }));
    expect(await openEditor(user, "node/MEMORY.md", "Memory")).toHaveValue(
      "Node",
    );
    expect(review()).not.toBeChecked();
    expect(apply()).toBeDisabled();
    await user.click(review());
    await createWithSelection(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined, {
      soul: "Local edit",
      memory: "Node",
    });
  });

  it("discards a reviewed import on Cancel without sending it on later creation", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([]);
    await startImport(user);
    const requests = vi.spyOn(globalThis, "fetch");
    await user.upload(
      screen.getByLabelText("Choose files"),
      new File(["Local notes"], "MEMORY.md"),
    );
    const include = await screen.findByRole("checkbox", {
      name: "Include memory",
    });
    await user.click(include);
    expect(apply()).toBeDisabled();
    await user.click(include);
    await user.click(review());
    expect(apply()).toBeEnabled();
    await user.click(apply());
    expect(submit()).toBeEnabled();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCreate).not.toHaveBeenCalled();
    expect(requests).not.toHaveBeenCalled();

    await open(user);
    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined);
  });

  it("offers the picked account's own models, and starts over with another account or opening", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([OLD, HOME, WORK]);

    await open(user);
    expect(await offered(user, account())).toEqual([
      "Default",
      "Work (Codex)",
      "Home (Claude Code)",
    ]);
    expect(
      screen.queryByRole("combobox", { name: "Model" }),
    ).not.toBeInTheDocument();
    expect(asked).toEqual([]);

    await pickOption(user, account(), "Work (Codex)");
    await pickOption(user, model(), "Fake Beta");
    await pickOption(user, account(), "Home (Claude Code)");
    expect(model().textContent).toBe("Auto");
    await pickOption(user, model(), "Fake Dawn");
    expect(await offered(user, model())).toEqual([
      "Auto",
      "Fake Dawn",
      "Custom…",
    ]);

    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", {
      accountId: 4,
      model: "fake-dawn",
    });
    expect(asked).toEqual([
      { account_id: 3, refresh: true },
      { account_id: 4, refresh: true },
    ]);

    await user.click(screen.getByRole("button", { name: "New bot" }));
    expect(screen.getByRole("textbox", { name: "Bot name" })).toHaveValue("");
    expect(account().textContent).toBe("Default");
  });

  it("keeps a listed selection through a failed refresh and retries for new models", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([HOME]);
    await open(user);
    await pickOption(user, account(), "Home (Claude Code)");
    await pickOption(user, model(), "Fake Dawn");

    const stream = new TransformStream<Uint8Array>();
    vi.spyOn(globalThis, "fetch").mockImplementationOnce(async () => {
      await new Response(stream.readable).text();
      return Response.json({ error: "unavailable" }, { status: 503 });
    });
    await user.click(refresh());
    expect(model()).toHaveTextContent("Fake Dawn");
    expect(refresh()).toBeDisabled();
    expect(submit()).toBeDisabled();
    await act(() => stream.writable.close());
    expect(await screen.findByRole("alert")).toHaveTextContent("Fake Dawn");
    expect(model()).toHaveTextContent("Fake Dawn");
    await create(user);
    expect(onCreate).not.toHaveBeenCalled();

    catalogs[4] = [
      ["fake-dawn", "Fake Dawn"],
      ["fake-new", "Fake New"],
    ];
    await user.click(refresh());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(model()).toHaveTextContent("Fake Dawn");
    await pickOption(user, model(), "Fake New");
    expect(asked.at(-1)).toEqual({ account_id: 4, refresh: true });
    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", {
      accountId: 4,
      model: "fake-new",
    });
  });

  it("requires a valid custom ID and keeps it across a catalog refresh", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([HOME]);
    catalogs[4] = [];
    await open(user);
    await pickOption(user, account(), "Home (Claude Code)");
    expect(await screen.findByText(/Model list unavailable/u)).toBeVisible();
    await pickOption(user, model(), "Custom…");
    expect(customId()).toHaveFocus();
    expect(submit()).toBeDisabled();
    await user.type(customId(), "bad id");
    await create(user);
    expect(onCreate).not.toHaveBeenCalled();
    expect(customId()).toHaveFocus();
    expect(customId()).toHaveAccessibleDescription(/Up to 96/u);

    await user.clear(customId());
    await user.type(customId(), " fake-next:1.2 ");
    catalogs[4] = [["fake-dawn", "Fake Dawn"]];
    await user.click(refresh());
    expect(customId()).toHaveValue(" fake-next:1.2 ");
    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", {
      accountId: 4,
      model: "fake-next:1.2",
    });
  });

  it("resets a custom ID on account change and sends the new one with a reviewed import", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([HOME, WORK]);
    await startImport(user);
    await user.upload(
      screen.getByLabelText("Choose files"),
      new File(["Be kind."], "SOUL.md"),
    );
    expect(await openEditor(user, "SOUL.md", "Personality")).toHaveValue(
      "Be kind.",
    );
    await user.click(review());
    await user.click(apply());
    await pickOption(user, account(), "Work (Codex)");
    await pickOption(user, model(), "Custom…");
    await user.type(customId(), "work-only");
    await pickOption(user, account(), "Home (Claude Code)");
    expect(model()).toHaveTextContent("Auto");
    await pickOption(user, model(), "Custom…");
    expect(customId()).toHaveValue("");
    await user.type(customId(), "home-preview");
    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith(
      "Scout",
      { accountId: 4, model: "home-preview" },
      { soul: "Be kind." },
    );
  });

  it("keeps an account that signed out as picked and creates nothing until it is changed", async () => {
    const user = userEvent.setup();
    const { onCreate, update } = show([WORK, HOME]);

    await open(user);
    await pickOption(user, account(), "Work (Codex)");
    await pickOption(user, model(), "Fake Alpha");
    update([{ ...WORK, status: "signed_out" }, HOME]);

    await create(user);
    expect(onCreate).not.toHaveBeenCalled();
    expect(account()).toHaveFocus();
    expect(account().textContent).toBe("Work (Codex)");
    expect(model().textContent).toBe("Fake Alpha");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Work (Codex) is no longer signed in.",
    );

    await pickOption(user, account(), "Default");
    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", undefined);
  });

  it("creates nothing on a model its account stopped offering", async () => {
    const user = userEvent.setup();
    const { onCreate, update } = show([WORK]);

    await open(user);
    await pickOption(user, account(), "Work (Codex)");
    await pickOption(user, model(), "Fake Alpha");
    catalogs[3] = [["fake-beta", "Fake Beta"]];
    update([{ ...WORK, lastCheck: 2 }]);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Fake Alpha is not available from this account right now.",
    );
    await create(user);
    expect(onCreate).not.toHaveBeenCalled();
    expect(model()).toHaveFocus();

    await pickOption(user, model(), "Auto");
    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", {
      accountId: 3,
      model: "",
    });
  });
});
