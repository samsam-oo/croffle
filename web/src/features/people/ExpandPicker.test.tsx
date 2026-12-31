import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import { RequestError } from "../connection/http";
import { ExpandPicker } from "./ExpandPicker";
import type { Contact, Local, Member, PeopleApi, Seat } from "./types";

const person = (id: string, more: Partial<Member> = {}): Member => ({
  id,
  name: id,
  bot: null,
  allow_bots: false,
  ...more,
});

const contact = (id: string): Contact => ({
  id,
  name: id,
  username: id.toLowerCase(),
  avatar: "",
  status: "",
  relation: "friend",
  bots: [],
  sharing: [],
});

const me = {
  id: "Lea",
  name: "Lea",
  username: "lea",
  avatar: "",
  status: "",
  role: "owner",
  suspended: false,
} as const;

/** Opens the dialog of a chat of Lea with `others`, of whom some may have left. */
async function open(
  others: readonly Member[],
  friends: readonly string[],
  social: PeopleApi["social"] = () => Promise.resolve(),
) {
  const user = userEvent.setup();
  const members = [person("Lea"), ...others];
  const known = members
    .filter(({ left_after: left }) => left === undefined)
    .map(({ id }): Seat => ({ user: id, bot_ids: [] }));
  const local: Local = {
    local: true,
    me: "Lea",
    bot_id: null,
    revision: 1,
    room: {
      id: "room",
      title: "Weekend",
      host: "Lea",
      status: "active",
      members,
      messages: [],
    },
  };
  const api: PeopleApi = {
    accounts: { me, members: [], can_invite: false },
    contacts: friends.map(contact),
    busy: false,
    account: () => Promise.resolve({}),
    roster: () => Promise.resolve([...known]),
    social: vi.fn(social),
  };
  render(
    <ExpandPicker
      api={api}
      local={local}
      bots={[]}
      blocked={false}
      onExpanded={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "Add people or bots" }));
  const dialog = within(await screen.findByRole("dialog"));
  return { user, dialog, api, known };
}

it("invites somebody who left again, and names whose server is too old for it", async () => {
  const { user, dialog, api, known } = await open(
    [person("Kai"), person("Ben", { left_after: 2 })],
    ["Kai", "Ben", "Ida"],
    (_, report) => {
      report?.("", "people.problem.oldServer");
      return Promise.reject(
        new RequestError(409, "old_server", { people: ["Ben", "Kai"] }),
      );
    },
  );
  const ben = await dialog.findByRole("checkbox", { name: /Ben/u });
  expect(ben).toHaveAccessibleDescription(/Left this chat before/u);
  expect(
    dialog.getByRole("checkbox", { name: /Ida/u }),
  ).not.toHaveAccessibleDescription(/Left/u);
  await user.click(ben);
  await user.click(dialog.getByRole("button", { name: "Add" }));
  expect(api.social).toHaveBeenCalledExactlyOnceWith(
    {
      op: "expand",
      room: "room",
      known,
      members: [...known, { user: "Ben", bot_ids: [] }],
      history: true,
    },
    expect.any(Function),
  );
  expect(await dialog.findByRole("alert")).toHaveTextContent(
    /of Ben, Kai needs/u,
  );
});

it("takes up to twenty people, without those who left", async () => {
  const others = Array.from({ length: 18 }, (_, index) => `P${String(index)}`);
  const { user, dialog } = await open(
    [
      ...others.map((id) => person(id)),
      person("Ben", { left_after: 2 }),
      person("Sam", { left_after: 3 }),
    ],
    [...others, "Ben", "Ida"],
  );
  expect(dialog.getByRole("status")).toHaveTextContent("19 of 20 people");
  await user.click(await dialog.findByRole("checkbox", { name: /Ida/u }));
  expect(dialog.getByRole("status")).toHaveTextContent("20 of 20 people");
  expect(dialog.getByRole("checkbox", { name: /Ben/u })).toBeDisabled();
});
