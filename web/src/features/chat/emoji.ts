import rows from "virtual:emoji";

import type { PlainKey } from "../../i18n";

/** An emoji of the picker. */
export interface Emoji {
  readonly emoji: string;
  /** From light to dark; empty where it has none. */
  readonly tones: readonly string[];
  readonly en: string;
  readonly ko: string;
  /** What it is found by in both languages, each `fold`ed: names, then words. */
  readonly names: readonly string[];
  readonly words: readonly string[];
}

/** Unicode's groups, by its number for each. */
export const EMOJI_GROUPS = [
  { group: 0, label: "chat.emoji.smileys" },
  { group: 1, label: "chat.emoji.people" },
  { group: 3, label: "chat.emoji.nature" },
  { group: 4, label: "chat.emoji.food" },
  { group: 5, label: "chat.emoji.travel" },
  { group: 6, label: "chat.emoji.activities" },
  { group: 7, label: "chat.emoji.objects" },
  { group: 8, label: "chat.emoji.symbols" },
  { group: 9, label: "chat.emoji.flags" },
] as const satisfies readonly { group: number; label: PlainKey }[];

/** The consonants that end a syllable, as those that start one. */
const ENDS: Readonly<Record<string, string>> = Object.fromEntries(
  Array.from("ᆨᆩᆫᆮᆯᆷᆸᆺᆻᆼᆽᆾᆿᇀᇁᇂ").map((end, at) => [
    end,
    Array.from("ᄀᄁᄂᄃᄅᄆᄇᄉᄊᄋᄌᄎᄏᄐᄑᄒ")[at] ?? end,
  ]),
);

/**
 * A text as it is searched. Hangul comes apart, so that a syllable still being
 * typed, whose end is the start of the next one, already finds the word.
 */
function fold(text: string): string {
  return text
    .normalize("NFKD")
    .toLowerCase()
    .replace(/[\u11a8-\u11ff]/gu, (end) => ENDS[end] ?? end);
}

/** The first Unicode version with emoji that devices in use may not draw. */
const RECENT = 13;

/**
 * Whether this device draws `emoji`: in its own colors, whatever the color of
 * the text, and as one picture, not as several side by side.
 */
function draws(context: CanvasRenderingContext2D, emoji: string): boolean {
  const { canvas } = context;
  const { width, height } = canvas;
  const inked = (color: string) => {
    context.clearRect(0, 0, width, height);
    context.fillStyle = color;
    context.fillText(emoji, 0, height / 2);
    return context.getImageData(0, 0, width, height).data;
  };
  const red = inked("red");
  const blue = inked("blue");
  return (
    context.measureText(emoji).width <= context.measureText("😀").width * 1.3 &&
    red.some((value) => value > 0) &&
    red.every((value, at) => value === blue[at])
  );
}

/** The versions of which this device draws no emoji, by one of each. */
function undrawn(): ReadonlySet<number> {
  const canvas = document.createElement("canvas");
  canvas.width = 32;
  canvas.height = 32;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  const missing = new Set<number>();
  if (context === null) return missing;
  context.textBaseline = "middle";
  context.font =
    '24px "Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji"';
  // Without any font for them there is nothing to tell them apart by.
  if (!draws(context, "😀")) return missing;
  const seen = new Set<number>();
  for (const [emoji, , version] of rows) {
    if (version < RECENT || seen.has(version)) continue;
    seen.add(version);
    if (!draws(context, emoji)) missing.add(version);
  }
  return missing;
}

function split(text: string): readonly string[] {
  return text === "" ? [] : text.split("|");
}

let loaded: ReadonlyMap<number, readonly Emoji[]> | undefined;

/** The emoji that this device draws, by group. */
export function emojiByGroup(): ReadonlyMap<number, readonly Emoji[]> {
  if (loaded !== undefined) return loaded;
  const missing = undrawn();
  const groups = new Map<number, Emoji[]>();
  for (const [emoji, group, version, en, enWords, ko, koWords, tones] of rows) {
    if (missing.has(version)) continue;
    const known = groups.get(group) ?? [];
    groups.set(group, known);
    known.push({
      emoji,
      tones: split(tones),
      en,
      ko,
      names: [fold(ko), fold(en)],
      words: [...split(koWords), ...split(enWords)].map(fold),
    });
  }
  loaded = groups;
  return groups;
}

/** How well `term` finds `emoji`, 0 best; null if it does not. */
function rank({ names, words }: Emoji, term: string): number | null {
  if (names.some((name) => name.startsWith(term)) || words.includes(term)) {
    return 0;
  }
  if (
    words.some((word) => word.startsWith(term)) ||
    names.some((name) => name.includes(` ${term}`))
  ) {
    return 1;
  }
  return names.some((name) => name.includes(term)) ||
    words.some((word) => word.includes(term))
    ? 2
    : null;
}

/** The emoji that every word of `query` finds, in either language. */
export function searchEmoji(query: string): readonly Emoji[] {
  const all = [...emojiByGroup().values()].flat();
  const typed = query.trim();
  const same = all.filter(
    ({ emoji, tones }) => emoji === typed || tones.includes(typed),
  );
  if (same.length > 0) return same;
  const terms = fold(typed).split(/\s+/u);
  return all
    .flatMap((emoji) => {
      let worst = 0;
      for (const term of terms) {
        const found = rank(emoji, term);
        if (found === null) return [];
        worst = Math.max(worst, found);
      }
      return [{ emoji, worst }];
    })
    .sort((a, b) => a.worst - b.worst)
    .map(({ emoji }) => emoji);
}
