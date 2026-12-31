/**
 * What the rules of a Discord or Slack connection may hold, checked before
 * they are saved, and ready-made sets of them. The engine checks them again
 * (engine/crates/channels/src/channels/policy.rs) and has the last word on a regular
 * expression, whose dialect the browser does not share.
 */
import { t, type PlainKey } from "../../i18n";
import type { Provider, Rules } from "./channels";

export const MAX_KEYWORDS = 32;
export const MAX_KEYWORD_BYTES = 200;
const MAX_EMOJI_BYTES = 64;

/** The rules a preset sets; everything else stays as it is. */
type PresetRules = Partial<Rules>;

export type PresetId = "replies" | "mention" | "thread" | "keywords" | "every";

export interface Preset {
  readonly id: PresetId;
  readonly label: PlainKey;
  readonly rules: PresetRules;
}

export const PRESETS: readonly Preset[] = [
  {
    // What a new connection follows, wherever its answers go.
    id: "replies",
    label: "channels.preset.replies",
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
    label: "channels.preset.mention",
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
    label: "channels.preset.thread",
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
    label: "channels.preset.keywords",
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
    label: "channels.preset.every",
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
function regexProblem(pattern: string) {
  // Escapes first, then classes: `\(?=` and `[(?=]` are not lookaround.
  const bare = pattern.replace(/\\./gsu, "").replace(/\[[^\]]*\]/gu, "");
  if (/\(\?<?[=!]/u.test(bare)) return "channels.keyword.lookaround";
  for (const [, escaped = ""] of pattern.matchAll(/\\(.)/gsu)) {
    if (/[1-9k]/u.test(escaped)) return "channels.keyword.backreference";
  }
  // Inline flags and `(?P<name>…)` are the engine's own: it checks those.
  if (/\(\?(?!:)/u.test(bare)) return null;
  try {
    return new RegExp(pattern).test("") ? "channels.keyword.everything" : null;
  } catch {
    return "channels.keyword.invalid";
  }
}

/** Why these keywords cannot be used together with their match options. */
export function keywordsProblem({
  keywords,
  match_mode: mode,
  case_sensitive: exactCase,
}: Pick<Rules, "keywords" | "match_mode" | "case_sensitive">): string | null {
  if (keywords.length > MAX_KEYWORDS) {
    return t("channels.keyword.tooMany", { max: MAX_KEYWORDS });
  }
  const seen = new Set<string>();
  for (const keyword of keywords) {
    if (keyword === "" || keyword !== keyword.trim()) {
      return t("channels.keyword.blank");
    }
    if (/\p{Cc}/u.test(keyword)) {
      return t("channels.keyword.control");
    }
    if (bytes(keyword) > MAX_KEYWORD_BYTES) {
      return t("channels.keyword.long", { max: MAX_KEYWORD_BYTES });
    }
    const same =
      exactCase || mode === "regex" ? keyword : keyword.toLowerCase();
    if (seen.has(same)) return t("channels.keyword.twice", { keyword });
    seen.add(same);
    const pattern = mode === "regex" ? regexProblem(keyword) : null;
    if (pattern !== null) return t(pattern, { keyword });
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
      : t("channels.emoji.slack");
  }
  const custom = /^\w{2,32}:\d{1,20}$/u.test(emoji);
  // Keycap emoji start with a plain digit, `#`, or `*`.
  const unicode =
    /^[\d#*]*\P{ASCII}+$/u.test(emoji) &&
    !/[\s\p{Cc}]/u.test(emoji) &&
    bytes(emoji) <= MAX_EMOJI_BYTES;
  return custom || unicode ? null : t("channels.emoji.discord");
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
    found.push(t("channels.picks.all"));
  } else {
    if (rules.mention) found.push(t("channels.picks.mentions"));
    if (
      rules.replied &&
      (provider !== "slack" ||
        threads === "after_mention" ||
        threads === "after_reply")
    ) {
      found.push(t("channels.picks.replies"));
    }
    if (keywords.length > 0) {
      found.push(t("channels.picks.keywords", { count: keywords.length }));
    }
  }
  if (threads === "all") found.push(t("channels.picks.threads"));
  if (base && rules.dm) found.push(t("channels.picks.dm"));
  return found;
}

const UNITS = [
  [86_400, "channels.duration.days"],
  [3600, "channels.duration.hours"],
  [60, "channels.duration.minutes"],
] as const;

/** Whole seconds in the largest unit that fits them exactly. */
export function duration(seconds: number): string {
  const [size, unit] = UNITS.find(([length]) => seconds % length === 0) ?? [
    1,
    "channels.duration.seconds",
  ];
  return t(unit, { count: seconds / size });
}
