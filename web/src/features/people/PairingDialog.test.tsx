import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { accountLink } from "../../test/links";
import { RequestError } from "../connection/http";
import { dayOf } from "./links";
import { PairingDialog } from "./PairingDialog";
import type { PeopleApi } from "./types";

const DAY = 86_400_000;
const token = "ab".repeat(32);

function show(op: "pair" | "invite" = "pair") {
  const account = vi.fn<PeopleApi["account"]>();
  const onClose = vi.fn();
  const api: PeopleApi = {
    accounts: {
      me: {
        id: "a".repeat(32),
        username: "mina",
        name: "Mina",
        role: "owner",
        status: "",
        avatar: "",
        suspended: false,
      },
      members: [],
      can_invite: true,
    },
    contacts: [],
    busy: false,
    account,
    roster: vi.fn(),
    social: vi.fn(),
  };
  render(
    <PairingDialog
      api={api}
      op={op}
      returnFocus={{ current: null }}
      onClose={onClose}
    />,
  );
  return { account, onClose, user: userEvent.setup() };
}

const press = (name: string) => screen.getByRole("button", { name });
const reusable = () => screen.getByRole("checkbox", { name: "Reusable" });

afterEach(() => {
  vi.useRealTimers();
});

describe("making a link", () => {
  it("starts with one use in five minutes and sends each other expiry as chosen", async () => {
    const { account, user } = show();
    expect(press("5 minutes")).toHaveAttribute("aria-pressed", "true");
    expect(reusable()).not.toBeChecked();
    expect(
      screen.getByText("Works once, within 5 minutes of making it."),
    ).toBeVisible();
    account.mockRejectedValue(new RequestError(503, "unavailable", {}));
    for (const [name, expiry] of [
      ["1 hour", "1h"],
      ["1 day", "1d"],
      ["7 days", "7d"],
      ["No expiry", "never"],
    ] as const) {
      await user.click(press(name));
      await user.click(press("Create link"));
      expect(account).toHaveBeenLastCalledWith({
        op: "pair",
        expiry,
        reusable: false,
      });
      expect(screen.getByRole("alert")).toHaveTextContent(
        "Could not create the link. Try again.",
      );
    }
  });

  it("says plainly, without a warning, what a reusable link without expiry does", async () => {
    const { account, user } = show();
    await user.click(press("No expiry"));
    expect(screen.getByText(/can sign in to your account/u)).toBeVisible();
    await user.click(reusable());
    expect(screen.queryByText(/can sign in to your account/u)).toBeNull();
    expect(
      screen.getByText("Works any number of times until you cancel it."),
    ).toBeVisible();
    account.mockResolvedValueOnce({
      token,
      link: accountLink({ expires_at_ms: null, reusable: true }),
    });
    await user.click(press("Create link"));
    expect(await screen.findByText("Reusable · No expiry")).toBeVisible();
    expect(account).toHaveBeenCalledExactlyOnceWith({
      op: "pair",
      expiry: "never",
      reusable: true,
    });
  });

  it("ends a day of one's own at 11:59 pm here, and takes no other day", async () => {
    const { account, user } = show("invite");
    await user.click(press("Custom"));
    const field = screen.getByLabelText("Expiry date");
    const create = press("Create link");
    for (const day of [
      "",
      dayOf(Date.now() - DAY),
      dayOf(Date.now() + 400 * DAY),
    ]) {
      fireEvent.change(field, { target: { value: day } });
      expect(field).toBeInvalid();
      expect(create).toBeDisabled();
    }
    const day = dayOf(Date.now() + 10 * DAY);
    fireEvent.change(field, { target: { value: day } });
    expect(create).toBeEnabled();
    account.mockResolvedValueOnce({
      token,
      link: accountLink({ kind: "invite" }),
    });
    await user.click(create);
    const [year, month, date] = day.split("-").map(Number);
    expect(account).toHaveBeenCalledExactlyOnceWith({
      op: "invite",
      expiry: "date",
      reusable: false,
      expires_at_ms: new Date(
        year ?? 0,
        (month ?? 0) - 1,
        date,
        23,
        59,
      ).getTime(),
    });
    expect(screen.queryByRole("img")).toBeNull();
  });

  it.each([
    ["No expiry", /Up to 5 pairing links can have no expiry/u],
    ["1 day", /Too many links are still usable/u],
  ])("explains the limit for %s and keeps the choices", async (name, text) => {
    const { account, user } = show();
    await user.click(press(name));
    account.mockRejectedValueOnce(new RequestError(429, "limited", {}));
    await user.click(press("Create link"));
    expect(await screen.findByRole("alert")).toHaveTextContent(text);
    expect(press(name)).toHaveAttribute("aria-pressed", "true");
  });

  it("takes the link away when it ends by the engine's clock, and never at once for a far day", async () => {
    vi.useFakeTimers();
    const { account } = show();
    const skew = -40 * DAY;
    account.mockResolvedValueOnce({
      token,
      link: accountLink({
        created_at_ms: Date.now() + skew,
        expires_at_ms: Date.now() + skew + 3_600_000,
      }),
    });
    await act(async () => {
      fireEvent.click(press("Create link"));
      await vi.advanceTimersByTimeAsync(0);
    });
    const link = { name: "Pairing link" };
    await act(() => vi.advanceTimersByTimeAsync(3_599_999));
    expect(screen.getByRole("textbox", link)).toBeVisible();
    await act(() => vi.advanceTimersByTimeAsync(1));
    expect(screen.queryByRole("textbox", link)).toBeNull();
    expect(screen.getByText("Link expired.")).toBeVisible();
  });

  it("keeps a link that outlasts the longest timer", async () => {
    vi.useFakeTimers();
    const { account } = show();
    account.mockResolvedValueOnce({
      token,
      link: accountLink({ expires_at_ms: Date.now() + 300 * DAY }),
    });
    await act(async () => {
      fireEvent.click(press("Create link"));
      await vi.advanceTimersByTimeAsync(0);
    });
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(screen.getByRole("textbox", { name: "Pairing link" })).toBeVisible();
  });
});
