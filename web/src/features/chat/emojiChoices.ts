/**
 * The emoji last used on this device, and its skin tone. Apps whose webview
 * forgets its storage as they end start without either (see preferences.ts).
 */
const RECENT_ENTRY = "croffle.recent-emoji";
const TONE_ENTRY = "croffle.emoji-tone";

/** One row of the picker. */
const MAX_RECENT = 8;

/** 0 for the yellow ones, else 1, light, to 5, dark. */
export type Tone = 0 | 1 | 2 | 3 | 4 | 5;

export const TONES: readonly Tone[] = [0, 1, 2, 3, 4, 5];

function read(entry: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(entry) ?? "null");
  } catch {
    // Storage denied, or not JSON: as without a choice.
    return null;
  }
}

function write(entry: string, value: unknown): void {
  try {
    localStorage.setItem(entry, JSON.stringify(value));
  } catch {
    // Storage denied or full: nothing is kept.
  }
}

export function recentEmoji(): readonly string[] {
  const kept = read(RECENT_ENTRY);
  return Array.isArray(kept)
    ? kept
        .filter((emoji): emoji is string => typeof emoji === "string")
        .slice(0, MAX_RECENT)
    : [];
}

export function noteEmoji(emoji: string): void {
  write(
    RECENT_ENTRY,
    [emoji, ...recentEmoji().filter((other) => other !== emoji)].slice(
      0,
      MAX_RECENT,
    ),
  );
}

export function emojiTone(): Tone {
  const kept = read(TONE_ENTRY);
  return TONES.find((tone) => tone === kept) ?? 0;
}

export function saveEmojiTone(tone: Tone): void {
  write(TONE_ENTRY, tone);
}
