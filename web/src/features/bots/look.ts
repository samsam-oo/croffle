/** What a bot's drawn picture is made of: at most one part in each slot. */

import { t, type PlainKey } from "../../i18n";

export type Slot = "shape" | "glaze" | "eyes" | "head" | "neck" | "temper";

export interface Part {
  readonly id: string;
  readonly slot: Slot;
  /** In the language of the app at the moment it is read. */
  readonly label: string;
}

type IdOf<K> = K extends `bots.look.${infer Id}` ? Id : never;

function part(id: IdOf<PlainKey>, slot: Slot): Part {
  return {
    id,
    slot,
    get label() {
      return t(`bots.look.${id}`);
    },
  };
}

export const PARTS: readonly Part[] = [
  part("crescent", "shape"),
  part("waffle", "shape"),
  part("triangle", "shape"),
  part("twist", "shape"),
  part("round", "shape"),
  part("heart", "shape"),
  part("bite", "shape"),
  part("caramel", "glaze"),
  part("berry", "glaze"),
  part("sky", "glaze"),
  part("mint", "glaze"),
  part("lemon", "glaze"),
  part("violet", "glaze"),
  part("coral", "glaze"),
  part("graphite", "glaze"),
  part("round-glasses", "eyes"),
  part("square-glasses", "eyes"),
  part("sunglasses", "eyes"),
  part("heart-glasses", "eyes"),
  part("eyepatch", "eyes"),
  part("chef-hat", "head"),
  part("beret", "head"),
  part("beanie", "head"),
  part("cap", "head"),
  part("crown", "head"),
  part("headphones", "head"),
  part("graduation-cap", "head"),
  part("party-hat", "head"),
  part("ribbon", "head"),
  part("flower", "head"),
  part("bow-tie", "neck"),
  part("necktie", "neck"),
  part("scarf", "neck"),
  part("relaxed", "temper"),
  part("lively", "temper"),
  part("meticulous", "temper"),
  part("shy", "temper"),
  part("cool", "temper"),
  part("quirky", "temper"),
];

/** In the order of the words. A new one goes last: saved looks stay the same. */
const SLOTS: readonly Slot[] = [
  "shape",
  "glaze",
  "eyes",
  "head",
  "neck",
  "temper",
];
/** As many as the engine keeps. */
const MOST = 6;

const byId = new Map(PARTS.map((part) => [part.id, part]));

/** The known part chosen for a slot, if any. */
export function chosen(look: string, slot: Slot): Part | undefined {
  for (const word of look.split(" ")) {
    const part = byId.get(word);
    if (part?.slot === slot) return part;
  }
  return undefined;
}

/**
 * `look` with `id` in its slot instead of what was there; null empties the
 * slot. Words a newer version wrote stay while there is room for them. Equal
 * choices give equal strings.
 */
export function choose(look: string, slot: Slot, id: string | null): string {
  const known = SLOTS.map((each) =>
    each === slot ? id : chosen(look, each)?.id,
  );
  const unknown = look.split(" ").filter((word) => !byId.has(word));
  return [...new Set([...known, ...unknown])]
    .filter(Boolean)
    .slice(0, MOST)
    .join(" ");
}
