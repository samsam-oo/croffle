/**
 * What the rules of a Discord or Slack connection may hold, checked before
 * they are saved, and ready-made sets of them. The engine checks them again
 * (engine/src/channels/policy.rs) and has the last word on a regular
 * expression, whose dialect the browser does not share.
 */
import type { Provider, Rules } from "./channels";

export const MAX_KEYWORDS = 32;
export const MAX_KEYWORD_BYTES = 200;
const MAX_EMOJI_BYTES = 64;

/** The rules a preset sets; everything else stays as it is. */
type PresetRules = Partial<Rules>;

export type PresetId = "replies" | "mention" | "thread" | "keywords" | "every";

export interface Preset {
  readonly id: PresetId;
  readonly label: string;
  readonly rules: PresetRules;
}

export const PRESETS: readonly Preset[] = [
  {
    // What a new connection follows, wherever its answers go.
    id: "replies",
    label: "Mentions and replies",
    rules: {
      mention: true,
      replied: true,
      all: false,
      threads: "after_mention",
      channel_follow: 0,
    },
  },
  {
    id: "mention",
    label: "When mentioned",
    rules: {
      mention: true,
      replied: false,
      all: false,
      threads: "mention",
      channel_follow: 0,
    },
  },
  {
    id: "thread",
    label: "Mention, then a thread",
    rules: {
      mention: true,
      replied: false,
      all: false,
      reply: "thread",
      threads: "after_mention",
      channel_follow: 0,
    },
  },
  {
    id: "keywords",
    label: "Keywords only",
    rules: {
      mention: false,
      replied: false,
      all: false,
      threads: "never",
      channel_follow: 0,
    },
  },
  {
    id: "every",
    label: "Every message",
    rules: { mention: true, all: true, threads: "all", channel_follow: 0 },
  },
];

/** The preset these rules follow, whatever else they set. */
export function presetOf(rules: Rules): PresetId | null {
  const found = PRESETS.find((preset) =>
    Object.entries(preset.rules).every(
      ([key, value]) => rules[key as keyof Rules] === value,
    ),
  );
  return found?.id ?? null;
}

/**
 * `rules` with `change`, and without the options that no longer apply: the
 * engine refuses them, and their controls are not shown.
 */
export function changed(
  rules: Rules,
  change: Partial<Rules>,
  provider: Provider,
): Rules {
  const next = { ...rules, ...change };
  return {
    ...next,
    broadcast:
      next.broadcast && provider === "slack" && next.reply !== "channel",
    initiator_only: next.initiator_only && next.threads !== "all",
  };
}

const bytes = (text: string) => new TextEncoder().encode(text).length;

/** Why the engine would refuse a regular expression, as far as known here. */
function regexProblem(pattern: string): string | null {
  // Escapes first, then classes: `\(?=` and `[(?=]` are not lookaround.
  const bare = pattern.replace(/\\./gsu, "").replace(/\[[^\]]*\]/gu, "");
  if (/\(\?<?[=!]/u.test(bare)) return "cannot use lookahead or lookbehind.";
  for (const [, escaped = ""] of pattern.matchAll(/\\(.)/gsu)) {
    if (/[1-9k]/u.test(escaped)) return "cannot use backreferences.";
  }
  // Inline flags and `(?P<name>…)` are the engine's own: it checks those.
  if (/\(\?(?!:)/u.test(bare)) return null;
  try {
    return new RegExp(pattern).test("")
      ? "would match every message. Make it need some text."
      : null;
  } catch {
    return "is not a valid regular expression.";
  }
}

/** Why these keywords cannot be used together with their match options. */
export function keywordsProblem({
  keywords,
  match_mode: mode,
  case_sensitive: exactCase,
}: Pick<Rules, "keywords" | "match_mode" | "case_sensitive">): string | null {
  if (keywords.length > MAX_KEYWORDS) {
    return `Use up to ${String(MAX_KEYWORDS)} keywords.`;
  }
  const seen = new Set<string>();
  for (const keyword of keywords) {
    if (keyword === "" || keyword !== keyword.trim()) {
      return "A keyword cannot be empty or start or end with a space.";
    }
    if (/\p{Cc}/u.test(keyword)) {
      return "A keyword cannot contain line breaks or control characters.";
    }
    if (bytes(keyword) > MAX_KEYWORD_BYTES) {
      return `A keyword can be up to ${String(MAX_KEYWORD_BYTES)} bytes long.`;
    }
    const same =
      exactCase || mode === "regex" ? keyword : keyword.toLowerCase();
    if (seen.has(same)) return `“${keyword}” is listed twice.`;
    seen.add(same);
    const pattern = mode === "regex" ? regexProblem(keyword) : null;
    if (pattern !== null) return `“${keyword}” ${pattern}`;
  }
  return null;
}

/** An emoji as the provider's API names it, from what people type or paste. */
export function emojiName(typed: string, provider: Provider): string {
  const text = typed.trim();
  return provider === "slack"
    ? text.replace(/^:(.+):$/u, "$1")
    : text.replace(/^<a?:(\w+:\d+)>$/u, "$1");
}

/** Why the provider would not take this status reaction; empty is none. */
export function emojiProblem(emoji: string, provider: Provider): string | null {
  if (emoji === "") return null;
  if (provider === "slack") {
    return /^(?!:)[a-z0-9_+':-]{1,100}(?<!:)$/u.test(emoji)
      ? null
      : "Enter the emoji’s Slack name, such as eyes.";
  }
  const custom = /^\w{2,32}:\d{1,20}$/u.test(emoji);
  // Keycap emoji start with a plain digit, `#`, or `*`.
  const unicode =
    /^[\d#*]*\P{ASCII}+$/u.test(emoji) &&
    !/[\s\p{Cc}]/u.test(emoji) &&
    bytes(emoji) <= MAX_EMOJI_BYTES;
  return custom || unicode
    ? null
    : "Enter one emoji, or name:ID for a custom one.";
}

/**
 * What these rules pick, in words; empty when nothing can start an answer.
 * `base` rules alone cover direct messages. Slack knows a reply to the bot
 * only in threads, where not every thread mode counts it.
 */
export function picks(
  rules: Rules,
  provider: Provider,
  base: boolean,
): string[] {
  const { all, keywords, threads } = rules;
  const found: string[] = [];
  if (all) {
    found.push("every channel message");
  } else {
    if (rules.mention) found.push("mentions");
    if (
      rules.replied &&
      (provider !== "slack" ||
        threads === "after_mention" ||
        threads === "after_reply")
    ) {
      found.push("replies to the bot");
    }
    if (keywords.length > 0) {
      found.push(
        keywords.length === 1
          ? "1 keyword"
          : `${String(keywords.length)} keywords`,
      );
    }
  }
  if (threads === "all") found.push("every thread message");
  if (base && rules.dm) found.push("direct messages");
  return found;
}

const UNITS = [
  [86_400, "day"],
  [3600, "hour"],
  [60, "minute"],
  [1, "second"],
] as const;

/** Whole seconds in the largest unit that fits them exactly. */
export function duration(seconds: number): string {
  const [size, unit] = UNITS.find(([length]) => seconds % length === 0) ?? [
    1,
    "second",
  ];
  const count = seconds / size;
  return `${String(count)} ${unit}${count === 1 ? "" : "s"}`;
}
