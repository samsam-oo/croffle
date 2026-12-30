import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { openOptions, pickOption } from "../../test/select";
import type { Account } from "./api";
import { ImageGeneration } from "./ImageGeneration";
import { IMAGES, type ImagePolicy } from "./imagePolicy";
import { PolicyAutosave } from "./policyAutosave";
import { usePolicies } from "./usePolicies";

const BOTS = [{ id: 1, name: "Helper", sessionId: 11n }];

function account(id: number, label: string, extra: Partial<Account> = {}) {
  return {
    id,
    provider: "codex",
    label,
    status: "signed_in",
    lastCheck: null,
    accountLabel: null,
    ...extra,
  } satisfies Account;
}

const WORK = account(3, "Work");
const HOME = account(4, "Home", { provider: "claude" });
const SPARE = account(5, "Spare");
const EVERY = [WORK, HOME, SPARE];

const engine = {
  stored: { mode: "auto" } as ImagePolicy,
  offline: false,
  saved: [] as unknown[],
};

beforeEach(() => {
  engine.stored = { mode: "auto" };
  engine.offline = false;
  engine.saved = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((_path: string, { body }: RequestInit) => {
      if (typeof body === "string") {
        if (engine.offline) return Promise.reject(new TypeError("offline"));
        const sent = JSON.parse(body) as {
          bot_id: number;
          images: ImagePolicy;
        };
        engine.saved.push(sent.images);
        engine.stored = sent.images;
        return Promise.resolve(Response.json({ ok: true }));
      }
      return Promise.resolve(
        Response.json({ bots: [{ bot_id: 1, images: engine.stored }] }),
      );
    }),
  );
});

/** The section of the bot 1; `changed` is another device's change. */
async function show(accounts: readonly Account[] = EVERY) {
  const store = new PolicyAutosave("fake-key", IMAGES);
  const Page = ({ revision }: { readonly revision: bigint }) => (
    <ImageGeneration
      settings={usePolicies(store, revision, BOTS)}
      accounts={accounts}
      failed={false}
      botId={1}
    />
  );
  const { rerender } = render(<Page revision={0n} />);
  await screen.findByRole("combobox");
  let revision = 0n;
  return {
    changed: (stored: ImagePolicy) => {
      engine.stored = stored;
      revision += 1n;
      rerender(<Page revision={revision} />);
    },
  };
}

const mode = () => screen.getByRole("combobox", { name: /^Accounts for/u });

/** The accounts in the list, top to bottom. */
const listed = () =>
  screen
    .queryAllByRole("button", { name: /^Account \d+: /u })
    .map((button) => button.getAttribute("aria-label"));

/** What the open account list offers. */
const offered = (row: number) =>
  within(screen.getByRole("group", { name: `Account ${String(row)}` }))
    .getAllByRole("button")
    .map((button) => button.textContent);

async function pick(user: UserEvent, row: number, name: string) {
  await user.click(
    within(
      screen.getByRole("group", { name: `Account ${String(row)}` }),
    ).getByRole("button", { name }),
  );
}

describe("the accounts for a bot's pictures", () => {
  it("saves a list of Codex accounts, each once, as it is made and moved", async () => {
    const user = userEvent.setup();
    await show();
    expect(mode()).toHaveTextContent("Automatic");
    await pickOption(user, mode(), "Choose accounts");

    // Without an account there is nothing to save, and nothing looks saved.
    expect(screen.getByText("Saved once you choose an account.")).toBeVisible();
    expect(engine.saved).toEqual([]);
    expect(offered(1)).toEqual(["Work (Codex)", "Spare (Codex)"]);
    await pick(user, 1, "Spare (Codex)");
    await waitFor(() => {
      expect(engine.saved).toEqual([{ mode: "chosen", accounts: [5] }]);
    });
    // The only one cannot be removed: the list is never empty.
    expect(screen.queryByRole("button", { name: "Remove 1" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Add account" }));
    expect(offered(2)).toEqual(["Work (Codex)"]);
    await pick(user, 2, "Work (Codex)");
    await user.click(screen.getByRole("button", { name: "Move 2 up" }));
    await waitFor(() => {
      expect(engine.saved.at(-1)).toEqual({ mode: "chosen", accounts: [3, 5] });
    });
    expect(listed()).toEqual([
      "Account 1: Work (Codex)",
      "Account 2: Spare (Codex)",
    ]);
    expect(screen.getByRole("button", { name: "Add account" })).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Remove 1" }));
    await waitFor(() => {
      expect(engine.saved.at(-1)).toEqual({ mode: "chosen", accounts: [5] });
    });
  });

  it("goes back to what is saved when no account is chosen", async () => {
    const user = userEvent.setup();
    engine.stored = { mode: "off" };
    await show();
    await pickOption(user, mode(), "Choose accounts");
    await user.click(screen.getByRole("button", { name: "Remove 1" }));
    expect(mode()).toHaveTextContent("Off");
    expect(engine.saved).toEqual([]);
  });

  it("says that no chosen account is left, never that it is automatic", async () => {
    const user = userEvent.setup();
    engine.stored = { mode: "chosen", accounts: [] };
    await show();
    expect(mode()).toHaveTextContent("Choose accounts");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "No chosen account is left.",
    );
    expect(engine.saved).toEqual([]);

    await user.click(screen.getByRole("button", { name: "Add account" }));
    await pick(user, 1, "Work (Codex)");
    await waitFor(() => {
      expect(engine.saved).toEqual([{ mode: "chosen", accounts: [3] }]);
    });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("marks a chosen account that is signed out", async () => {
    engine.stored = { mode: "chosen", accounts: [5, 3] };
    await show([WORK, HOME, account(5, "Spare", { status: "signed_out" })]);
    const [first, second] = screen.getAllByRole("listitem");
    expect(first).toHaveTextContent(/Spare.*Signed out/u);
    expect(second).not.toHaveTextContent("Signed out");
  });

  it("says where to add a Codex account when there is none", async () => {
    await show([HOME]);
    expect(screen.getByText("No Codex account yet.")).toBeVisible();
    expect(screen.getByText(/Add one in AI Accounts/u)).toBeVisible();
  });

  it("keeps a list that was not saved until a retry, or another device's change", async () => {
    const user = userEvent.setup();
    engine.stored = { mode: "chosen", accounts: [3, 5] };
    const { changed } = await show();
    engine.offline = true;
    await user.click(screen.getByRole("button", { name: "Move 1 down" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Not saved: the engine is unreachable.",
    );
    expect(listed()[0]).toBe("Account 1: Spare (Codex)");
    engine.offline = false;
    await user.click(
      screen.getByRole("button", { name: "Retry saving image generation" }),
    );
    await waitFor(() => {
      expect(engine.saved).toEqual([{ mode: "chosen", accounts: [5, 3] }]);
    });

    engine.offline = true;
    await user.click(screen.getByRole("button", { name: "Move 1 down" }));
    await screen.findByRole("alert");
    // The same accounts in another order are another list.
    changed({ mode: "chosen", accounts: [3] });
    await waitFor(() => {
      expect(listed()).toEqual(["Account 1: Work (Codex)"]);
    });
    expect(screen.getByRole("status")).toHaveTextContent(
      "Changed on another device.",
    );
  });

  it("offers the three ways, and gives up an unfinished choice for another device's", async () => {
    const user = userEvent.setup();
    const { changed } = await show();
    const options = await openOptions(user, mode());
    expect(options.map(({ textContent }) => textContent)).toEqual([
      "Automatic",
      "Choose accounts",
      "Off",
    ]);
    await pickOption(user, mode(), "Choose accounts");
    changed({ mode: "off" });
    await waitFor(() => {
      expect(mode()).toHaveTextContent("Off");
    });
    expect(listed()).toEqual([]);
  });
});
