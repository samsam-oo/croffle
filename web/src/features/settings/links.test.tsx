import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { accountLink } from "../../test/links";
import { changed } from "../connection/changes";
import type { AccountLink } from "../people/links";
import type { User } from "../people/types";
import { LinksPage, UsableLinks } from "./Links";

const KEY = "fake-device-key-for-tests-only";
const me: User = {
  id: "a".repeat(32),
  username: "alex",
  name: "Alex",
  role: "owner",
  status: "",
  avatar: "",
  suspended: false,
};
const noor: User = {
  ...me,
  id: "b".repeat(32),
  username: "noor",
  name: "Noor",
};
const accounts = { me, members: [me, noor] };

const engine = {
  links: [] as AccountLink[],
  sent: [] as unknown[],
  refusal: null as Response | null,
};

const device = (n: number, changes: Partial<AccountLink> = {}) =>
  accountLink({
    id: String(n).repeat(32),
    created_at_ms: Date.now() - n * 60_000,
    expires_at_ms: null,
    ...changes,
  });

beforeEach(() => {
  engine.links = [];
  engine.sent = [];
  engine.refusal = null;
  window.history.replaceState(null, "", "/settings/devices");
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (path === "/api/links") {
      return Promise.resolve(Response.json({ links: engine.links }));
    }
    const change = JSON.parse(init.body as string) as { id: string };
    engine.sent.push(change);
    if (engine.refusal !== null) return Promise.resolve(engine.refusal);
    engine.links = engine.links.filter(({ id }) => id !== change.id);
    return Promise.resolve(Response.json({}));
  });
});
afterEach(() => {
  vi.useRealTimers();
});

const rows = () => screen.getAllByRole("listitem");
const props = { engineKey: KEY, online: true, accounts };

describe("usable links", () => {
  it("shows three of one kind beside the devices and leads to the others", async () => {
    engine.links = [
      device(1),
      device(2, { kind: "invite" }),
      device(3, { reusable: true, use_count: 2 }),
      device(4),
      device(5),
      device(6),
    ];
    const user = userEvent.setup();
    render(<UsableLinks {...props} kind="device" />);
    expect(await screen.findAllByRole("listitem")).toHaveLength(3);
    expect(screen.queryByText("Invitation link")).toBeNull();
    expect(rows()[1]).toHaveTextContent(/Reusable.*No expiry · Used 2 times/u);
    expect(rows()[0]).not.toHaveTextContent(/Used|Reusable|Alex/u);
    await user.click(screen.getByRole("button", { name: "2 more" }));
    expect(window.location.pathname).toBe("/settings/links");
  });

  it("names who made an invitation", async () => {
    engine.links = [
      device(1, { kind: "invite" }),
      device(2, { kind: "invite", issued_by: noor.id }),
    ];
    render(<UsableLinks {...props} kind="invite" />);
    await screen.findByText("Alex");
    expect(rows()[0]).toHaveTextContent(/Alex · Created/u);
    expect(rows()[1]).toHaveTextContent(/Noor · Created/u);
  });

  it("asks before it cancels, then moves the focus to the list", async () => {
    engine.links = [
      device(1, { kind: "invite", reusable: true, use_count: 1 }),
      device(2),
    ];
    const user = userEvent.setup();
    render(<LinksPage {...props} />);
    const first = await screen.findByRole("button", {
      name: /^Cancel Invitation link/u,
    });
    await user.click(first);
    const question = within(
      screen.getByRole("dialog", { name: "Cancel this invitation link?" }),
    );
    expect(question.getByText(/Accounts already created stay/u)).toBeVisible();
    await user.click(question.getByRole("button", { name: "Close" }));
    expect(engine.sent).toEqual([]);
    expect(first).toHaveFocus();

    await user.click(first);
    await user.click(screen.getByRole("button", { name: "Cancel link" }));
    await waitFor(() => {
      expect(screen.queryByText("Invitation link")).toBeNull();
    });
    expect(engine.sent).toEqual([
      { op: "cancel_link", kind: "invite", id: "1".repeat(32) },
    ]);
    expect(rows()).toHaveLength(1);
    expect(document.body).not.toHaveFocus();
  });

  it("keeps a link it could not cancel, and drops one the engine no longer knows", async () => {
    engine.links = [device(1)];
    engine.refusal = Response.json({ error: "unavailable" }, { status: 503 });
    const user = userEvent.setup();
    render(<LinksPage {...props} />);
    await user.click(
      await screen.findByRole("button", { name: /^Cancel Pairing link/u }),
    );
    await user.click(screen.getByRole("button", { name: "Cancel link" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not cancel the link. Try again.",
    );
    engine.links = [];
    engine.refusal = Response.json({ error: "invalid" }, { status: 400 });
    await user.click(screen.getByRole("button", { name: "Cancel link" }));
    expect(await screen.findByText("No usable links.")).toBeVisible();
  });

  it("drops a link the moment it expires without a new read, and adds one made elsewhere", async () => {
    vi.useFakeTimers();
    engine.links = [
      device(1, { expires_at_ms: Date.now() + 30_000 }),
      device(2, { kind: "invite" }),
    ];
    render(<LinksPage {...props} />);
    await act(() => vi.advanceTimersByTimeAsync(29_999));
    expect(rows()).toHaveLength(2);
    await act(() => vi.advanceTimersByTimeAsync(2));
    expect(rows()).toHaveLength(1);
    expect(screen.queryByText("Pairing link")).toBeNull();

    engine.links = [device(3), ...engine.links.slice(1)];
    await act(async () => {
      changed(KEY, [RpcMethod.LINKS_LIST]);
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(rows()).toHaveLength(2);
  });

  it("shows ten at a time on its own page", async () => {
    engine.links = Array.from({ length: 12 }, (_, index) =>
      device(1, { id: index.toString(16).padStart(32, "0") }),
    );
    const user = userEvent.setup();
    render(<LinksPage {...props} />);
    expect(await screen.findAllByRole("listitem")).toHaveLength(10);
    await user.click(screen.getByRole("button", { name: "Show more" }));
    expect(rows()).toHaveLength(12);
    expect(screen.queryByRole("button", { name: "Show more" })).toBeNull();
  });
});
