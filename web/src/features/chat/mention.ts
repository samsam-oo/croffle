import { t } from "../../i18n";
import { botLabels } from "../labels";
import { leadFirst } from "./recipients";

/** A bot that a message of a chat can be addressed to. */
export interface Participant {
  readonly id: number;
  /** In a shared room `id` is a negative mention slot; only our own bot has a local ID. */
  readonly botId?: number | undefined;
  /** In a shared room, which bot it is, whatever slot it has by now. */
  readonly key?: string;
  /** Its name as the engine matches it; empty for a bot that is gone. */
  readonly name: string;
  /** What to call it: its name, numbered where several bots share it. */
  readonly label: string;
  /**
   * Left out for a member of a group or shared room. `"own"` is the bot of a
   * one-to-one chat, and `"guest"` any other bot of the account, which
   * answers only a message that names it.
   */
  readonly part?: "own" | "guest";
}

/**
 * What a mention can name: one participant, or `"all"` for `@all`, every
 * member of the group, never a guest.
 */
export type MentionTarget = Participant | "all";

/** Whether `target` is a bot that is not of the chat. */
export function isGuest(target: MentionTarget): boolean {
  return target !== "all" && target.part === "guest";
}

/**
 * How `target` is listed to mention: everyone as `@all`, and a participant
 * by its label, with "(lead)" for the `lead` of a group.
 */
export function participantLabel(
  target: MentionTarget,
  lead: number | null,
): string {
  if (target === "all") {
    return t("composer.mention.everyone");
  }
  return target.id === lead
    ? t("composer.mention.lead", { name: target.label })
    : target.label;
}

/**
 * Whether `participants` are those of a one-to-one chat. There `@all` is
 * text, and so is all from the first leading `@` on that names no one.
 */
export function oneToOne(participants: readonly Participant[]): boolean {
  return participants[0]?.part === "own";
}

/** The members of a group, its lead first; undefined in a one-to-one chat. */
export function membersOf(
  participants: readonly Participant[],
): readonly Participant[] | undefined {
  return oneToOne(participants)
    ? undefined
    : participants.filter((participant) => !isGuest(participant));
}

/** A span of a message, as UTF-16 offsets from its start, end exclusive. */
export interface Span {
  readonly start: number;
  readonly end: number;
}

/** One mention of a message's leading mentions, `@` included. */
interface Token extends Span {
  readonly target: MentionTarget;
  /** Only the app reads it, in a draft; the engine needs `@#ID` instead. */
  readonly alias?: true;
}

/** Reads the mention whose `@` is at `at` in `text`, or null. */
type Reader = (
  text: string,
  at: number,
  participants: readonly Participant[],
) => Token | null;

/** A leading mention of a stored message, and how to show it. */
export interface Mention extends Span {
  /** What it shows as, `@` included, never with an ID. */
  readonly label: string;
}

/** White space as the engine reads it: Unicode `White_Space`. */
const SPACE = /\p{White_Space}/u;

/** Where the white space that starts at `from` in `text` ends. */
function skipSpace(text: string, from: number): number {
  let at = from;
  while (at < text.length && SPACE.test(text.charAt(at))) {
    at += 1;
  }
  return at;
}

/**
 * Whom a message of a private chat can name: the members of a group, its
 * `lead` first, or the `lead` alone where there are no others, then the other
 * `bots` of the account as guests. Named from `bots` and labelled as
 * everywhere else, numbered over all `bots`. In `useMemo` pass the `t` of
 * `useT` as `say`.
 */
export function participantsOf(
  lead: number,
  members: readonly number[],
  bots: readonly { readonly id: number; readonly name: string }[],
  say = t,
): readonly Participant[] {
  const direct = members.length < 2;
  const ids = direct ? [lead] : leadFirst(lead, members);
  const names = new Map(bots.map((bot) => [bot.id, bot.name]));
  const labels = botLabels([
    ...bots,
    ...ids
      .filter((id) => !names.has(id))
      .map((id) => ({ id, name: say("composer.unknownBot") })),
  ]);
  const named = (id: number): Participant => ({
    id,
    name: names.get(id) ?? "",
    label: labels.get(id) ?? "",
  });
  return [
    ...ids.map((id): Participant =>
      direct ? { ...named(id), part: "own" } : named(id),
    ),
    ...bots
      .filter(({ id }) => !ids.includes(id))
      .map(({ id }): Participant => ({ ...named(id), part: "guest" })),
  ];
}

/** Text that begins with `at` and then white space or its end. */
function claims(text: string, at: string): boolean {
  if (!text.startsWith(at)) {
    return false;
  }
  const next = text.charAt(at.length);
  return next === "" || SPACE.test(next);
}

/**
 * How a draft names `target` in its leading mentions, never by ID: `@all`
 * for every member, else `@Name` where the engine reads that as this
 * participant whatever follows. Otherwise a form the engine does not know,
 * which `wireText` turns into `@#ID`: the numbered label of a shared name,
 * `@Name (2)`, or, where that could still be read as something else (`@all`,
 * an ID, the start of a longer name), the label in quotes, `@"Name"`.
 */
export function mentionOf(
  target: MentionTarget,
  participants: readonly Participant[],
): string {
  if (target === "all") {
    return "@all";
  }
  const { id, name, label } = target;
  const taken = (form: string) =>
    participants.some(
      (other) =>
        other.id !== id &&
        (claims(other.name, form) || claims(other.label, form)),
    );
  if (
    name !== "" &&
    !name.startsWith("#") &&
    !claims(name, "all") &&
    !taken(name)
  ) {
    return `@${name}`;
  }
  if (
    !label.startsWith("#") &&
    !claims(label, "all") &&
    !taken(label) &&
    mentionAt(`@${label}`, 0, participants) === null
  ) {
    return `@${label}`;
  }
  let form = `"${label}"`;
  while (taken(form)) {
    form = `"${form}"`;
  }
  return `@${form}`;
}

/**
 * The mention whose `@` is at `at` in `text`, the way the engine reads one:
 * `@#ID` of a participant, `@all`, else `@` and the longest participant
 * name, each followed by white space or the end. Of several with that name,
 * the only one that is no guest is meant. Null when it names no one, such as
 * `@all` in a one-to-one chat, or it could be either of two.
 */
function mentionAt(
  text: string,
  at: number,
  participants: readonly Participant[],
): Token | null {
  const rest = text.slice(at + 1);
  // `@#` and digits is always an ID, even of no participant.
  const numeric = /^#([0-9]+)(?=\p{White_Space}|$)/u.exec(rest);
  if (numeric !== null) {
    const id = BigInt(numeric[1] ?? "");
    const named = participants.find(
      (participant) => BigInt(participant.id) === id,
    );
    return named === undefined
      ? null
      : { target: named, start: at, end: at + 1 + numeric[0].length };
  }
  if (claims(rest, "all")) {
    return oneToOne(participants)
      ? null
      : { target: "all", start: at, end: at + 4 };
  }
  let found: Participant | null = null;
  let tied = false;
  for (const participant of participants) {
    const { name } = participant;
    if (name === "" || !claims(rest, name)) {
      continue;
    }
    if (
      found === null ||
      name.length > found.name.length ||
      (name.length === found.name.length &&
        isGuest(found) &&
        !isGuest(participant))
    ) {
      found = participant;
      tied = false;
    } else if (
      name.length === found.name.length &&
      isGuest(found) === isGuest(participant)
    ) {
      tied = true;
    }
  }
  return found === null || tied
    ? null
    : { target: found, start: at, end: at + 1 + found.name.length };
}

/**
 * The mention whose `@` is at `at` in a draft: as the engine reads it, or
 * the longer form `mentionOf` gives a participant whose name alone will not
 * do.
 */
function draftMentionAt(
  text: string,
  at: number,
  participants: readonly Participant[],
): Token | null {
  const rest = text.slice(at);
  let found = mentionAt(text, at, participants);
  for (const participant of participants) {
    const form = mentionOf(participant, participants);
    const end = at + form.length;
    if (
      form !== `@${participant.name}` &&
      end > (found?.end ?? at) &&
      claims(rest, form)
    ) {
      found = { target: participant, start: at, end, alias: true };
    }
  }
  return found;
}

/**
 * The leading mentions of `text`, each read by `read`: after any white
 * space, each `@` mention and the white space after it, while the next
 * starts with `@`. `end` is
 * where the last mention ends, or the first character that is not white
 * space when there is none; `valid` is false when an `@` there names no
 * single participant and the engine refuses it, the mentions before it
 * still listed. In a one-to-one chat such an `@` starts the message instead.
 */
function leadingMentions(
  text: string,
  participants: readonly Participant[],
  read: Reader,
): {
  readonly tokens: readonly Token[];
  readonly end: number;
  readonly valid: boolean;
} {
  const tokens: Token[] = [];
  let end = skipSpace(text, 0);
  let at = end;
  while (text.charAt(at) === "@") {
    const token = read(text, at, participants);
    if (token === null) {
      return { tokens, end, valid: oneToOne(participants) };
    }
    tokens.push(token);
    end = token.end;
    at = skipSpace(text, end);
  }
  return { tokens, end, valid: true };
}

/** `text` with each of `tokens`, in order, written as `form` says. */
function rewrite(
  text: string,
  tokens: readonly Token[],
  form: (token: Token, written: string) => string,
): string {
  let next = "";
  let from = 0;
  for (const token of tokens) {
    const { start, end } = token;
    next += text.slice(from, start) + form(token, text.slice(start, end));
    from = end;
  }
  return next + text.slice(from);
}

/** What a stored mention shows as: as written, or a name for an ID. */
function shownAs(
  { target }: Token,
  written: string,
  participants: readonly Participant[],
): string {
  return /^@#[0-9]+$/u.test(written)
    ? mentionOf(target, participants)
    : written;
}

/**
 * Where each leading mention of a stored message that names a participant
 * or all of them is, `@` included and the white space around it not, up to
 * one that names no single participant, and what to show there.
 */
export function mentionRanges(
  text: string,
  participants: readonly Participant[],
): readonly Mention[] {
  return leadingMentions(text, participants, mentionAt).tokens.map((token) => {
    const { start, end } = token;
    return {
      start,
      end,
      label: shownAs(token, text.slice(start, end), participants),
    };
  });
}

/**
 * A stored message as people read it: its leading mentions by ID named as
 * a draft names them, everything else as written. All of it without
 * participants, where nothing is a mention.
 */
export function shownMentions(
  text: string,
  participants: readonly Participant[] | undefined,
): string {
  return participants === undefined
    ? text
    : rewrite(
        text,
        leadingMentions(text, participants, mentionAt).tokens,
        (token, written) => shownAs(token, written, participants),
      );
}

/** Read draft aliases directly when the destination travels separately from the text. */
export function draftAddresses(
  text: string,
  participants: readonly Participant[],
) {
  return leadingMentions(text, participants, draftMentionAt);
}

/** Where each leading mention of a draft is, like `mentionRanges`. */
export function draftMentions(
  text: string,
  participants: readonly Participant[],
): readonly Span[] {
  return draftAddresses(text, participants).tokens;
}

/**
 * The message a draft sends: its leading mentions the engine does not know
 * as written become `@#ID`; everything else goes as typed.
 */
export function wireText(
  text: string,
  participants: readonly Participant[] | undefined,
): string {
  return participants === undefined
    ? text
    : rewrite(
        text,
        leadingMentions(text, participants, draftMentionAt).tokens,
        ({ target, alias }, written) =>
          alias === true && target !== "all"
            ? `@#${target.id.toString()}`
            : written,
      );
}

/**
 * A draft written for the participants `from`, for those of `to`: a mention
 * only the app reads keeps naming the same bot after names or participants
 * changed, and goes when that bot is no longer one of them. In a shared room
 * every mention does, and one of a bot that is gone names no one instead: it
 * must reach neither another bot nor everyone.
 */
export function carryMentions(
  text: string,
  from: readonly Participant[] | undefined,
  to: readonly Participant[] | undefined,
): string {
  if (from === to || from === undefined || to === undefined) {
    return text;
  }
  return rewrite(
    text,
    leadingMentions(text, from, draftMentionAt).tokens,
    ({ target, alias }, written) => {
      if (target === "all" || (alias !== true && target.key === undefined)) {
        return written;
      }
      const now = to.find((participant) =>
        target.key === undefined
          ? participant.id === target.id
          : participant.key === target.key,
      );
      if (now !== undefined) {
        return mentionOf(now, to);
      }
      return target.key === undefined ? "" : `@"${target.label}"`;
    },
  );
}

/**
 * The participants a message goes to, in the order its leading mentions name
 * them, each once, `@all` standing for every member, the lead first, and a
 * one-to-one chat's own bot before its guests; without a leading mention, the
 * lead or own bot, the first of `participants`. Null when an `@` among the
 * leading mentions of a group names no single participant, which the engine
 * refuses.
 */
export function recipientsOf(
  text: string,
  participants: readonly Participant[],
): readonly Participant[] | null {
  const { tokens, valid } = leadingMentions(text, participants, mentionAt);
  if (!valid) {
    return null;
  }
  if (tokens.length === 0) {
    return participants.slice(0, 1);
  }
  const found: Participant[] = [];
  const add = (participant: Participant) => {
    if (!found.includes(participant)) {
      found.push(participant);
    }
  };
  for (const { target } of tokens) {
    if (target === "all") {
      participants.filter((other) => !isGuest(other)).forEach(add);
    } else {
      add(target);
    }
  }
  return found.sort(
    (a, b) => Number(b.part === "own") - Number(a.part === "own"),
  );
}

/**
 * Who the message `text` is to, by label. Null when it is to the bot of a
 * one-to-one chat alone, which goes without saying, or to no one.
 */
export function addresseesOf(
  text: string,
  participants: readonly Participant[],
): string | null {
  const to = recipientsOf(text, participants);
  return to === null || to.every(({ part }) => part === "own")
    ? null
    : to.map(({ label }) => label).join(", ");
}

/**
 * The participants to read the stored message `text` with, which the engine
 * gave to bot `botId` first: `participants`, or undefined where its leading
 * `@` is text. In a one-to-one chat it is when it would name another bot
 * than that, as in a message from before mentions were read there, one in
 * the chat of a connected app, or one to a bot renamed since.
 */
export function readersOf(
  text: string,
  botId: bigint,
  participants: readonly Participant[] | undefined,
): readonly Participant[] | undefined {
  return participants !== undefined &&
    oneToOne(participants) &&
    recipientsOf(text, participants)?.[0]?.id !== Number(botId)
    ? undefined
    : participants;
}

/**
 * The text the engine reads a command from: what follows its leading
 * mentions of `participants`; without participants, or where a leading `@`
 * names no single one, all of `text`.
 */
export function unmentioned(
  text: string,
  participants: readonly Participant[] | undefined,
): string {
  if (participants === undefined) {
    return text;
  }
  const { tokens, end, valid } = leadingMentions(text, participants, mentionAt);
  return valid && tokens.length > 0 ? text.slice(end) : text;
}

// How each final consonant of a Hangul syllable splits into the final it
// keeps and the leading consonant (from U+1100) of a next syllable, finals
// in Unicode order: ㄱ ㄲ ㄳ ㄴ ㄵ ㄶ ㄷ ㄹ ㄺ ㄻ ㄼ ㄽ ㄾ ㄿ ㅀ ㅁ ㅂ ㅄ ㅅ ㅆ ㅇ ㅈ ㅊ ㅋ ㅌ ㅍ ㅎ.
const FINALS: readonly (readonly [number, number])[] = [
  [0, 0],
  [0, 1],
  [1, 9],
  [0, 2],
  [4, 12],
  [4, 18],
  [0, 3],
  [0, 5],
  [8, 0],
  [8, 6],
  [8, 7],
  [8, 9],
  [8, 16],
  [8, 17],
  [8, 18],
  [0, 6],
  [0, 7],
  [17, 9],
  [0, 9],
  [0, 10],
  [0, 11],
  [0, 12],
  [0, 14],
  [0, 15],
  [0, 16],
  [0, 17],
  [0, 18],
];

/**
 * `text` for matching: case folded, and Hangul split into its letters, a
 * consonant typed alone (`ㅌ`) read as the start of a syllable.
 */
function fold(text: string): string {
  return text.toLowerCase().normalize("NFKD");
}

/**
 * `query` read as the start of a next syllable where an input method may
 * still show it as the final of the last one: `텟` while `테스` is typed.
 * Null when the query does not end in a syllable with a final.
 */
function unfinished(query: string): string | null {
  const syllable = query.charCodeAt(query.length - 1) - 0xac00;
  // NaN for an empty query fails the range check.
  if (!(syllable >= 0 && syllable <= 11171) || syllable % 28 === 0) {
    return null;
  }
  const final = syllable % 28;
  const [kept, next] = FINALS[final - 1] ?? [0, 0];
  return (
    query.slice(0, -1) +
    String.fromCharCode(0xac00 + syllable - final + kept, 0x1100 + next)
  );
}

/** Whether `query`, typed after `@`, could be meant for `participant`. */
function matches(
  participant: Participant,
  query: string,
  participants: readonly Participant[],
): boolean {
  const id = /^#0*([0-9]*)$/u.exec(query);
  if (id !== null && participant.id.toString().startsWith(id[1] ?? "")) {
    return true;
  }
  // Its label, or its mention as a draft has it; no query has a line break.
  const name = fold(
    `${participant.label}\n${mentionOf(participant, participants).slice(1)}`,
  );
  const alternative = unfinished(query);
  return (
    name.includes(fold(query)) ||
    (alternative !== null && name.includes(fold(alternative)))
  );
}

/**
 * While the caret is in one of the leading mentions of `text` being typed,
 * where its `@` is, what it reads as so far, and what matches what is typed
 * up to the caret: the participants of the chat no other leading mention
 * names, then `"all"` where the query starts `all` and a member of the group
 * is still left out, then the guests not named. A one-to-one chat's own bot,
 * which answers anyway, only counts once a guest is named. Null when the
 * caret is before the first `@`, past a line break in its mention, or in the
 * body after a mention and white space that no name goes on with.
 */
function typing(
  text: string,
  caret: number,
  participants: readonly Participant[],
): {
  readonly at: number;
  readonly token: Token | null;
  readonly found: readonly MentionTarget[];
} | null {
  let at = skipSpace(text, 0);
  if (text.charAt(at) !== "@") {
    return null;
  }
  let token = draftMentionAt(text, at, participants);
  // On to the next mention while the caret is past this one.
  for (;;) {
    if (caret <= at) {
      return null;
    }
    if (token === null || caret <= token.end) {
      break;
    }
    const next = skipSpace(text, token.end);
    if (text.charAt(next) !== "@" || caret <= next) {
      break;
    }
    at = next;
    token = draftMentionAt(text, at, participants);
  }
  const query = text.slice(at + 1, caret);
  if (/[\n\r\u2028\u2029]/u.test(query)) {
    return null;
  }
  const others = leadingMentions(
    text,
    participants,
    draftMentionAt,
  ).tokens.filter((other) => other.start !== at);
  const everyone = others.some((other) => other.target === "all");
  const joined = others.some((other) => isGuest(other.target));
  const left = participants.filter(
    (participant) =>
      !others.some((other) => other.target === participant) &&
      (isGuest(participant) ||
        (participant.part === "own" ? joined : !everyone)),
  );
  const matching = left.filter((participant) =>
    matches(participant, query, participants),
  );
  const found: MentionTarget[] = matching.filter(
    (participant) => !isGuest(participant),
  );
  if (
    (membersOf(participants)?.length ?? 0) > 1 &&
    left.some((participant) => !isGuest(participant)) &&
    "all".startsWith(query)
  ) {
    found.push("all");
  }
  found.push(...matching.filter(isGuest));
  if (
    token !== null &&
    caret > token.end &&
    (/^\p{White_Space}*$/u.test(text.slice(token.end, caret)) ||
      found.length === 0)
  ) {
    return null;
  }
  return { at, token, found };
}

/**
 * What to offer while a leading mention is typed in `text` and the caret
 * is in it: the chat's bots that match, in their order, that no other
 * leading mention names, then `"all"` for `@all`, then the guests that match;
 * empty when none do, or null in a one-to-one chat, where it is just text.
 * Null too when the caret is not in a mention being typed: there is none, the
 * caret is before it, or a mention and white space are complete and no
 * longer name goes on with what follows.
 */
export function mentionSuggestions(
  text: string,
  caret: number,
  participants: readonly Participant[],
): readonly MentionTarget[] | null {
  const found = typing(text, caret, participants)?.found ?? null;
  return found?.length === 0 && oneToOne(participants) ? null : found;
}

/**
 * `text` addressed to `target` too, and where the caret goes: after its
 * mention and the one space that follows. The mention replaces the one
 * being typed at `caret` through the end of the word there; else it joins
 * the end of the leading mentions, which are kept, unless one names
 * `target` already. `@all` replaces the leading mentions of members, as it
 * names them all, and follows those of guests. A line break after the
 * replaced mention stays, and leading white space goes.
 */
export function completeMention(
  text: string,
  caret: number,
  target: MentionTarget,
  participants: readonly Participant[],
): { readonly text: string; readonly caret: number } {
  const leading = leadingMentions(text, participants, draftMentionAt);
  const first = skipSpace(text, 0);
  let start = leading.end;
  let end = leading.end;
  const typed = typing(text, caret, participants);
  // An unknown mention is replaced only while the caret is in its first
  // word, since whatever follows may be the message.
  if (
    typed !== null &&
    (typed.found.length > 0 || !SPACE.test(text.slice(typed.at, caret)))
  ) {
    // After white space the next word is not part of what was typed.
    const word = SPACE.test(text.charAt(caret - 1))
      ? ""
      : (/^\P{White_Space}*/u.exec(text.slice(caret))?.[0] ?? "");
    start = typed.at;
    end = Math.max(typed.token?.end ?? typed.at, caret + word.length);
  } else if (
    leading.tokens.some(
      (token) =>
        token.target === target || (token.target === "all" && !isGuest(target)),
    )
  ) {
    // Already addressed: the caret goes after the leading mentions.
    const after = Math.min(text.length, leading.end + 1);
    return { text, caret: after };
  }
  let guests = "";
  if (target === "all") {
    for (const token of leading.tokens) {
      if (isGuest(token.target) && (token.end <= start || token.start >= end)) {
        guests += `${text.slice(token.start, token.end)} `;
      }
    }
    start = first;
    end = Math.max(end, leading.end);
  }
  const before =
    guests +
    text.slice(first, start) +
    (start === leading.end && start > first ? " " : "");
  const rest = text.slice(end);
  const body = rest.slice(skipSpace(rest, 0));
  const space = rest.slice(0, rest.length - body.length);
  const line = space.search(/[\n\r\u2028\u2029]/u);
  const separator = line < 0 ? " " : space.slice(line);
  const mention = mentionOf(target, participants);
  return {
    text: `${before}${mention}${separator}${body}`,
    caret: before.length + mention.length + 1,
  };
}
