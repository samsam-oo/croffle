import { render, screen } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { openOptions, pickOption } from "../../test/select";
import type { Account } from "../ai/api";
import type { BotModel } from "../connection";
import { CreateBotDialog } from "./CreateBotDialog";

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
/** The accounts whose models were asked for, in order. */
let asked: number[];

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
    if (path !== "/api/ai/models" || typeof init.body !== "string") {
      return Promise.reject(new TypeError("offline"));
    }
    const { account_id: id } = JSON.parse(init.body) as { account_id: number };
    asked.push(id);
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

function show(accounts: Account[]) {
  const onCreate = vi.fn<(name: string, model?: BotModel) => void>();
  const view = (now: Account[]) => (
    <CreateBotDialog
      engineKey={KEY}
      ai={{
        state: { accounts: now, bots: [] },
        reload: () => Promise.resolve(),
        applyBot: vi.fn(),
      }}
      onCreate={onCreate}
      disabled={false}
    />
  );
  const { rerender } = render(view(accounts));
  return {
    onCreate,
    /** The accounts as a later load finds them. */
    update: (now: Account[]) => {
      rerender(view(now));
    },
  };
}

async function open(user: UserEvent) {
  await user.click(screen.getByRole("button", { name: "New bot" }));
  await user.type(screen.getByRole("textbox", { name: "Bot name" }), "Scout");
}

const account = () => screen.getByRole("combobox", { name: "AI account" });
const model = () => screen.getByRole("combobox", { name: "Model" });
const create = (user: UserEvent) =>
  user.click(screen.getByRole("button", { name: "Create bot" }));

/** The options `trigger` offers, as they read; closes its list again. */
async function offered(user: UserEvent, trigger: HTMLElement) {
  const options = await openOptions(user, trigger);
  const labels = options.map((option) => option.textContent);
  await user.keyboard("{Escape}");
  return labels;
}

describe("CreateBotDialog", () => {
  it("creates a bot by name alone, saying where to sign in without an account", async () => {
    const user = userEvent.setup();
    const { onCreate } = show([OLD]);

    await open(user);
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(
      screen.getByText(/sign in later in Settings → AI Accounts/),
    ).toBeInTheDocument();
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
    expect(await offered(user, model())).toEqual(["Auto", "Fake Dawn"]);

    await create(user);
    expect(onCreate).toHaveBeenCalledExactlyOnceWith("Scout", {
      accountId: 4,
      model: "fake-dawn",
    });
    expect(asked).toEqual([3, 4]);

    await user.click(screen.getByRole("button", { name: "New bot" }));
    expect(screen.getByRole("textbox", { name: "Bot name" })).toHaveValue("");
    expect(account().textContent).toBe("Default");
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
