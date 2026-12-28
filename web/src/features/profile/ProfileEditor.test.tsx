import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";

import type { Doc, Profile } from "./api";
import { ProfileEditor } from "./ProfileEditor";

const NOW = "2026-12-04T10:11:12.000Z";
const soul: Doc = {
  id: 1,
  title: "SOUL",
  summary: "",
  content: "Be direct.",
  role: "soul",
  skill: false,
  status: "active",
  version: 2,
  created_at: NOW,
  updated_at: NOW,
  links: [],
  backlinks: [],
  related: [],
  tags: [],
};
const original: Profile = {
  name: "Scout",
  bio: "",
  created_at: NOW,
  photo: "",
  soul,
  user: { ...soul, id: 2, title: "USER", role: "user", content: "" },
  memory: { ...soul, id: 3, title: "MEMORY", role: "memory", content: "" },
};

function editor(profile: Profile) {
  return (
    <ProfileEditor
      ref={null}
      engineKey={"ab".repeat(32)}
      botId={7}
      profile={profile}
      onCancel={vi.fn()}
      onReload={vi.fn()}
      onSaved={vi.fn()}
    />
  );
}

afterEach(() => {
  vi.unstubAllGlobals();
});

it("does not silently base an unsaved name change on a new personality", () => {
  const { rerender } = render(editor(original));
  const name = screen.getByLabelText("Bot name");
  fireEvent.change(name, { target: { value: "Maple" } });
  const save = screen.getByRole("button", { name: "Save changes" });
  expect(save).toBeEnabled();
  rerender(
    editor({
      ...original,
      soul: { ...soul, version: 3, content: "Be thorough." },
    }),
  );
  expect(name).toHaveValue("Maple");
  expect(screen.getByLabelText("Role and personality")).toHaveValue(
    "Be direct.",
  );
  expect(save).toBeDisabled();
  expect(screen.getByRole("alert")).toHaveTextContent("changed elsewhere");
});

it("keeps a rejected edit available to copy and only replaces it on explicit reload", async () => {
  const user = userEvent.setup();
  const latest = {
    ...original,
    name: "New name",
    soul: { ...soul, version: 3 },
  };
  vi.stubGlobal(
    "fetch",
    vi
      .fn()
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ code: "conflict" }), { status: 409 }),
      )
      .mockResolvedValueOnce(new Response(JSON.stringify(latest))),
  );
  const { rerender } = render(editor(original));
  const bio = screen.getByLabelText("Bio");
  await user.type(bio, "A research partner");
  await user.click(screen.getByRole("button", { name: "Save changes" }));
  const discard = await screen.findByRole("button", {
    name: "Discard and reload",
  });
  expect(bio).toHaveValue("A research partner");
  await user.click(discard);
  expect(await screen.findByDisplayValue("New name")).toBeInTheDocument();
  rerender(editor(latest));
  expect(bio).toHaveValue("");
  await user.type(bio, "New bio");
  expect(screen.getByRole("button", { name: "Save changes" })).toBeEnabled();
});

it("counts Unicode characters in a bio but UTF-8 bytes in a personality", () => {
  render(editor(original));
  const save = screen.getByRole("button", { name: "Save changes" });
  const bio = screen.getByLabelText("Bio");
  const role = screen.getByLabelText("Role and personality");
  fireEvent.change(bio, { target: { value: "\u{10400}".repeat(160) } });
  const personality = "\u{10400}".repeat(16_384);
  fireEvent.change(role, { target: { value: personality } });
  expect(save).toBeEnabled();
  fireEvent.change(role, { target: { value: `${personality}a` } });
  expect(role).toBeInvalid();
  expect(save).toBeDisabled();
  fireEvent.change(role, { target: { value: "" } });
  fireEvent.change(bio, { target: { value: "\u{10400}".repeat(161) } });
  expect(bio).toBeInvalid();
  expect(save).toBeDisabled();
});
