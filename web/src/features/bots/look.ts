/** What a bot's drawn picture is made of: at most one part in each slot. */

export type Slot = "shape" | "glaze" | "eyes" | "head" | "neck" | "temper";

export interface Part {
  readonly id: string;
  readonly slot: Slot;
  readonly label: string;
}

export const PARTS: readonly Part[] = [
  { id: "crescent", slot: "shape", label: "Croissant" },
  { id: "waffle", slot: "shape", label: "Waffle" },
  { id: "triangle", slot: "shape", label: "Triangle" },
  { id: "twist", slot: "shape", label: "Twist" },
  { id: "round", slot: "shape", label: "Round" },
  { id: "heart", slot: "shape", label: "Heart" },
  { id: "bite", slot: "shape", label: "Bitten waffle" },
  { id: "caramel", slot: "glaze", label: "Caramel" },
  { id: "berry", slot: "glaze", label: "Berry" },
  { id: "sky", slot: "glaze", label: "Sky" },
  { id: "mint", slot: "glaze", label: "Mint" },
  { id: "lemon", slot: "glaze", label: "Lemon" },
  { id: "violet", slot: "glaze", label: "Violet" },
  { id: "coral", slot: "glaze", label: "Coral" },
  { id: "graphite", slot: "glaze", label: "Graphite" },
  { id: "round-glasses", slot: "eyes", label: "Round glasses" },
  { id: "square-glasses", slot: "eyes", label: "Square glasses" },
  { id: "sunglasses", slot: "eyes", label: "Sunglasses" },
  { id: "heart-glasses", slot: "eyes", label: "Heart glasses" },
  { id: "eyepatch", slot: "eyes", label: "Eyepatch" },
  { id: "chef-hat", slot: "head", label: "Chef hat" },
  { id: "beret", slot: "head", label: "Beret" },
  { id: "beanie", slot: "head", label: "Beanie" },
  { id: "cap", slot: "head", label: "Cap" },
  { id: "crown", slot: "head", label: "Crown" },
  { id: "headphones", slot: "head", label: "Headphones" },
  { id: "graduation-cap", slot: "head", label: "Graduation cap" },
  { id: "party-hat", slot: "head", label: "Party hat" },
  { id: "ribbon", slot: "head", label: "Ribbon" },
  { id: "flower", slot: "head", label: "Flower" },
  { id: "bow-tie", slot: "neck", label: "Bow tie" },
  { id: "necktie", slot: "neck", label: "Necktie" },
  { id: "scarf", slot: "neck", label: "Scarf" },
  { id: "relaxed", slot: "temper", label: "Relaxed" },
  { id: "lively", slot: "temper", label: "Lively" },
  { id: "meticulous", slot: "temper", label: "Meticulous" },
  { id: "shy", slot: "temper", label: "Shy" },
  { id: "cool", slot: "temper", label: "Cool" },
  { id: "quirky", slot: "temper", label: "Quirky" },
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
