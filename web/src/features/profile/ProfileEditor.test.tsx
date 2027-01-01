import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";

import { botFigure, figureParts } from "../bots/botFigure";
import { PARTS, choose, chosen } from "../bots/look";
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
  look: "",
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

/** Answers each request in turn; returns what was sent. */
function serve(...replies: readonly Response[]): unknown[] {
  const sent: unknown[] = [];
  const left = [...replies];
  vi.stubGlobal("fetch", (_path: string, init: RequestInit) => {
    if (typeof init.body === "string")
      sent.push(JSON.parse(init.body) as unknown);
    const reply = left.shift();
    return reply
      ? Promise.resolve(reply)
      : Promise.reject(new Error("Unexpected request"));
  });
  return sent;
}

const conflict = () => Response.json({ code: "conflict" }, { status: 409 });

/** What the picture at the top is made of; it alone moves. */
const preview = () => {
  const moving = document.querySelectorAll("form [data-figure]");
  expect(moving).toHaveLength(1);
  return moving[0]?.getAttribute("data-figure");
};

/** The same for a name and a look, whose open parts the name gives. */
function figure(name: string, look = "") {
  const own = figureParts(name);
  return (["shape", "glaze", "temper"] as const).reduce(
    (all, slot) => (chosen(all, slot) ? all : choose(all, slot, own[slot])),
    look,
  );
}

/** A choice of a group, which it shows first. */
function choice(group: string, name: string) {
  const tab = screen.getByRole("tab", { name: group });
  if (tab.getAttribute("aria-selected") !== "true") fireEvent.click(tab);
  return within(screen.getByRole("radiogroup", { name: group })).getByRole(
    "radio",
    { name },
  );
}

const pictureOf = (radio: HTMLElement) =>
  radio.parentElement?.querySelector("img")?.getAttribute("src");

const saveButton = () => screen.getByRole("button", { name: "Save changes" });

afterEach(() => {
  vi.unstubAllGlobals();
});

it("previews chosen and removed accessories and saves the rest, with one it does not know", async () => {
  const user = userEvent.setup();
  const sent = serve(conflict());
  render(editor({ ...original, look: "beret monocle" }));
  const save = saveButton();
  expect(choice("Head", "Beret")).toBeChecked();
  expect(choice("Eyes", "None")).toBeChecked();
  expect(preview()).toBe(figure("Scout", "beret"));
  expect(save).toBeDisabled();

  await user.click(choice("Eyes", "Round glasses"));
  expect(choice("Eyes", "Round glasses")).toBeChecked();
  expect(preview()).toBe(figure("Scout", "round-glasses beret"));
  // Another slot's choices show it with what is chosen already.
  expect(pictureOf(choice("Neck", "Scarf"))).toBe(
    botFigure("Scout", "medium", "round-glasses beret scarf"),
  );
  await user.click(choice("Eyes", "None"));
  expect(save).toBeDisabled();
  await user.click(choice("Eyes", "Round glasses"));
  await user.click(choice("Head", "None"));
  expect(preview()).toBe(figure("Scout", "round-glasses"));
  await user.click(save);
  expect(sent).toMatchObject([{ op: "save", look: "round-glasses monocle" }]);
});

it("saves a chosen shape and color, and only what is left after Auto", async () => {
  const user = userEvent.setup();
  const sent = serve(conflict());
  // Neither is what the name alone gives.
  const parts = figureParts("Scout");
  const shape = PARTS.find(
    ({ slot, id }) => slot === "shape" && id !== parts.shape,
  );
  const glaze = PARTS.find(
    ({ slot, id }) => slot === "glaze" && id !== parts.glaze,
  );
  if (!shape || !glaze) throw new Error("Missing parts");
  render(editor(original));
  expect(choice("Shape", "Auto")).toBeChecked();
  await user.click(choice("Shape", shape.label));
  expect(preview()).toBe(figure("Scout", shape.id));
  expect(pictureOf(choice("Color", glaze.label))).toBe(
    botFigure("Scout", "medium", `${shape.id} ${glaze.id}`),
  );
  await user.click(choice("Color", glaze.label));
  expect(preview()).toBe(figure("Scout", `${shape.id} ${glaze.id}`));
  await user.click(choice("Shape", "Auto"));
  expect(choice("Shape", "Auto")).toBeChecked();
  expect(preview()).toBe(figure("Scout", glaze.id));
  await user.click(saveButton());
  expect(sent).toMatchObject([{ op: "save", look: glaze.id }]);
});

it("shows each personality on the bot and saves the chosen one last", async () => {
  const user = userEvent.setup();
  const sent = serve(conflict());
  render(editor({ ...original, look: "heart beret" }));
  expect(choice("Personality", "Auto")).toBeChecked();
  const tempers = PARTS.filter(({ slot }) => slot === "temper");
  const pictures = tempers.map(({ id, label }) => {
    const picture = pictureOf(choice("Personality", label));
    expect(picture).toBe(botFigure("Scout", "medium", `heart beret ${id}`));
    return picture;
  });
  expect(new Set(pictures).size).toBe(6);
  const { temper } = figureParts("Scout");
  const other = tempers.find(({ id }) => id !== temper);
  if (!other) throw new Error("Missing personality");
  await user.click(choice("Personality", other.label));
  expect(preview()).toBe(figure("Scout", `heart beret ${other.id}`));
  await user.click(choice("Personality", "Auto"));
  expect(preview()).toBe(figure("Scout", "heart beret"));
  expect(saveButton()).toBeDisabled();
  await user.click(choice("Personality", other.label));
  await user.click(saveButton());
  expect(sent).toMatchObject([{ op: "save", look: `heart beret ${other.id}` }]);
});

it("moves by keyboard between groups and choices, drawing only the group shown", async () => {
  const user = userEvent.setup();
  render(editor(original));
  screen.getByRole("button", { name: "Change photo" }).focus();
  await user.tab();
  expect(screen.getByRole("tab", { name: "Shape" })).toHaveFocus();
  await user.keyboard("{ArrowRight}{ArrowRight}{ArrowRight}");
  expect(screen.getByRole("tab", { name: "Eyes" })).toHaveFocus();
  const eyes = PARTS.filter(({ slot }) => slot === "eyes").length;
  // One more for None.
  expect(document.querySelectorAll("form img")).toHaveLength(eyes + 1);
  await user.tab();
  expect(choice("Eyes", "None")).toHaveFocus();
  await user.keyboard("{ArrowRight}");
  expect(choice("Eyes", "Round glasses")).toBeChecked();
  await user.tab();
  expect(screen.getByLabelText("Bot name")).toHaveFocus();
});

it("hides the look under a photo but saves it, and shows it after a reset", async () => {
  const user = userEvent.setup();
  const sent = serve(conflict());
  const photo = "/9j/AAAA";
  const { unmount } = render(editor({ ...original, photo, look: "crown" }));
  expect(screen.queryByRole("tablist")).toBeNull();
  const pictures = document.querySelectorAll("form img, form [data-figure]");
  expect(pictures).toHaveLength(1);
  expect(pictures[0]).toHaveAttribute("src", `data:image/jpeg;base64,${photo}`);
  await user.type(screen.getByLabelText("Bio"), "Baker");
  await user.click(saveButton());
  expect(sent).toMatchObject([{ photo, look: "crown", bio: "Baker" }]);
  unmount();

  render(editor({ ...original, photo, look: "crown" }));
  await user.click(screen.getByRole("button", { name: "Reset photo" }));
  expect(choice("Head", "Crown")).toBeChecked();
  expect(preview()).toBe(figure("Scout", "crown"));
});

it("keeps a chosen look after a conflict until an explicit reload", async () => {
  const user = userEvent.setup();
  const latest = {
    ...original,
    look: "sunglasses",
    soul: { ...soul, version: 3 },
  };
  serve(conflict(), Response.json(latest));
  render(editor(original));
  await user.click(choice("Neck", "Bow tie"));
  await user.click(saveButton());
  const reload = await screen.findByRole("button", {
    name: "Discard and reload",
  });
  expect(choice("Neck", "Bow tie")).toBeChecked();
  expect(preview()).toBe(figure("Scout", "bow-tie"));
  await user.click(reload);
  await waitFor(() => {
    expect(choice("Neck", "None")).toBeChecked();
  });
  expect(choice("Eyes", "Sunglasses")).toBeChecked();
  expect(preview()).toBe(figure("Scout", "sunglasses"));
});

it("asks before discarding a change to the look alone", async () => {
  const user = userEvent.setup();
  render(editor(original));
  await user.click(choice("Head", "Cap"));
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(
    screen.getByRole("dialog", { name: "Discard your changes?" }),
  ).toBeInTheDocument();
});

it("keeps a chosen shape through a rename while Auto follows the name", async () => {
  const user = userEvent.setup();
  render(editor({ ...original, look: "heart" }));
  const auto = () => pictureOf(choice("Shape", "Auto"));
  const name = screen.getByLabelText("Bot name");
  await user.clear(name);
  await user.type(name, "Maple");
  expect(preview()).toBe(figure("Maple", "heart"));
  // The choices wait until the name is entered.
  expect(auto()).toBe(botFigure("Scout", "medium"));
  await user.tab();
  expect(choice("Shape", "Heart")).toBeChecked();
  expect(auto()).toBe(botFigure("Maple", "medium"));
  expect(auto()).not.toBe(botFigure("Scout", "medium"));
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
  serve(conflict(), Response.json(latest));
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
