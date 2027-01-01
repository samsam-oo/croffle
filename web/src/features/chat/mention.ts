import { t } from "../../i18n";
import { botLabels } from "../labels";
import {
  chosenChats,
  withChatIds,
  withChatTitles,
  withChosenChats,
} from "./chatReferences";
import { leadFirst } from "./recipients";
import { parseAction } from "./text";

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
   * one-to-one chat, and `"guest"` any other bot of the account. In a direct
   * chat these are references only; in a group a named guest may answer.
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
 * Whether `participants` are those of a private one-to-one chat. Mentions
 * there are references only, and `@all` is literal.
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

/** One reference in a message, `@` included. */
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

/** A reference in a stored message, and how to show it. */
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

/** Whether a mention ends here, without matching a prefix of an email domain. */
function boundary(text: string, at: number): boolean {
  const next = text.charAt(at);
  return (
    next === "" ||
    SPACE.test(next) ||
    ",!?;:，。！？、".includes(next) ||
    (next === "." &&
      (at + 1 === text.length || SPACE.test(text.charAt(at + 1))))
  );
}

/** Text that begins with `at` and a mention boundary. */
function claims(text: string, at: string): boolean {
  return text.startsWith(at) && boundary(text, at.length);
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
 * name, ending at whitespace, supported punctuation or the end. Of several
 * with that name, the only one that is no guest is meant. Null when it names
 * no one, such as @all in a one-to-one chat, or could be either of two.
 */
function mentionAt(
  text: string,
  at: number,
  participants: readonly Participant[],
): Token | null {
  const rest = text.slice(at + 1);
  // `@#` and digits is always an ID, even of no participant.
  const numeric = /^#([0-9]+)/u.exec(rest);
  if (numeric !== null && boundary(rest, numeric[0].length)) {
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

// The same participants are used at every @ and on every caret movement.
// Build their (potentially ambiguous) display forms once, not per token.
const aliases = new WeakMap<
  readonly Participant[],
  readonly { readonly form: string; readonly participant: Participant }[]
>();

function draftAliases(participants: readonly Participant[]) {
  let forms = aliases.get(participants);
  if (forms === undefined) {
    forms = participants.flatMap((participant) => {
      const form = mentionOf(participant, participants);
      return form === `@${participant.name}` ? [] : [{ form, participant }];
    });
    aliases.set(participants, forms);
  }
  return forms;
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
  for (const { participant, form } of draftAliases(participants)) {
    const end = at + form.length;
    if (end > (found?.end ?? at) && claims(rest, form)) {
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
    // A command prefix is whitespace-separated. Punctuation belongs to
    // prose, so "@Ann, /run ..." must never become a command.
    if (token.end < text.length && !SPACE.test(text.charAt(token.end))) {
      break;
    }
    tokens.push(token);
    end = token.end;
    at = skipSpace(text, end);
  }
  return { tokens, end, valid: true };
}

/**
 * All references, without a boundary requirement before @. An `@` in the title
 * of a chat that a draft names addresses no one; a stored title has none.
 */
function references(
  text: string,
  participants: readonly Participant[],
  read: Reader,
): readonly Token[] {
  const tokens: Token[] = [];
  const chats = read === draftMentionAt ? chosenChats.in(text) : [];
  let at = text.indexOf("@");
  while (at !== -1) {
    const from = at;
    const chat = chats.find(({ start, end }) => start < from && from < end);
    const token = chat === undefined ? read(text, at, participants) : null;
    if (token !== null) tokens.push(token);
    at = text.indexOf("@", chat?.end ?? token?.end ?? at + 1);
  }
  return tokens;
}

/** Commands use only their leading addresses; their arguments stay literal. */
function messageTokens(
  text: string,
  participants: readonly Participant[],
  read: Reader,
): readonly Token[] {
  const leading = leadingMentions(text, participants, read);
  return parseAction(bodyOf(text, participants, leading)) === null
    ? references(text, participants, read)
    : leading.tokens;
}

/** What follows the addresses that `leading` found in `text`. */
function bodyOf(
  text: string,
  participants: readonly Participant[],
  { tokens, end, valid }: ReturnType<typeof leadingMentions>,
): string {
  return valid &&
    tokens.length > 0 &&
    (!oneToOne(participants) ||
      tokens.every(({ target }) => target === participants[0]))
    ? text.slice(end)
    : text;
}

/** Whether a draft is a command, whose arguments name no chat. */
export function isCommandDraft(
  text: string,
  participants: readonly Participant[] | undefined,
): boolean {
  return (
    parseAction(
      participants === undefined
        ? text
        : bodyOf(
            text,
            participants,
            leadingMentions(text, participants, draftMentionAt),
          ),
    ) !== null
  );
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
 * References anywhere in stored prose, and their display names. Commands
 * have only their whitespace-separated leading addresses; their arguments
 * are literal.
 */
export function mentionRanges(
  text: string,
  participants: readonly Participant[],
  all = true,
): readonly Mention[] {
  const read = participants[0]?.key === undefined ? mentionAt : draftMentionAt;
  return messageTokens(text, participants, read)
    .filter(({ target }) => all || target !== "all")
    .map((token) => {
      const { start, end } = token;
      return {
        start,
        end,
        label: shownAs(token, text.slice(start, end), participants),
      };
    });
}

/** `text` with the bots it names by ID named as a draft names them. */
function withBotNames(
  text: string,
  participants: readonly Participant[] | undefined,
): string {
  return participants === undefined
    ? text
    : rewrite(
        text,
        messageTokens(text, participants, mentionAt),
        (token, written) => shownAs(token, written, participants),
      );
}

/**
 * A stored message as people read it: its references by ID named as
 * a draft names them, chats by their title, everything else as written.
 * Without participants no bot is a mention.
 */
export function shownMentions(
  text: string,
  participants: readonly Participant[] | undefined,
): string {
  return withChatTitles(withBotNames(text, participants));
}

/** A message as it was sent, as a draft to go on with; see `wireText`. */
export function draftText(
  text: string,
  participants: readonly Participant[] | undefined,
): string {
  return withChosenChats(withBotNames(text, participants));
}

/** Read draft aliases directly when the destination travels separately from the text. */
export function draftAddresses(
  text: string,
  participants: readonly Participant[],
) {
  return leadingMentions(text, participants, draftMentionAt);
}

/** References anywhere in a draft, with the leading unknown-name safeguard. */
export function draftReferences(
  text: string,
  participants: readonly Participant[],
) {
  const leading = draftAddresses(text, participants);
  return { ...leading, tokens: references(text, participants, draftMentionAt) };
}

/**
 * Where a draft's references are, like `mentionRanges`, chats among them.
 * Without participants nobody is one, nor everyone.
 */
export function draftMentions(
  text: string,
  participants: readonly Participant[],
  all = true,
  chosen = chosenChats.forms(),
): readonly Span[] {
  const tokens =
    participants.length === 0
      ? []
      : messageTokens(text, participants, draftMentionAt).filter(
          ({ target }) => all || target !== "all",
        );
  const chats = isCommandDraft(text, participants)
    ? []
    : chosenChats.in(text, chosen);
  return chats.length === 0
    ? tokens
    : [...tokens, ...chats].sort((a, b) => a.start - b.start);
}

/**
 * The message a draft sends: reference aliases the engine does not know
 * become `@#ID`, and chats chosen for it `#[ID:Title]`; everything else goes
 * as typed, including command arguments.
 */
export function wireText(
  text: string,
  participants: readonly Participant[] | undefined,
): string {
  const named =
    participants === undefined
      ? text
      : rewrite(
          text,
          messageTokens(text, participants, draftMentionAt),
          ({ target, alias }, written) =>
            alias === true && target !== "all"
              ? `@#${target.id.toString()}`
              : written,
        );
  return isCommandDraft(text, participants) ? named : withChatIds(named);
}

/**
 * A draft written for the participants `from`, for those of `to`: a mention
 * only the app reads keeps naming the same bot after names or participants
 * changed. Direct and shared references to a bot that is gone remain
 * unresolved text, never reassigned to another bot or everyone.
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
    messageTokens(text, from, draftMentionAt),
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
      if (target.key === undefined && !oneToOne(from)) return "";
      // Preserve an unresolved reference without ever reassigning it to
      // another live bot, even one whose name is itself quoted.
      let orphan = `"${target.label}"`;
      while (draftMentionAt(`@${orphan}`, 0, to) !== null) {
        orphan = `"${orphan}"`;
      }
      return `@${orphan}`;
    },
  );
}

/**
 * A direct chat always goes to its own bot. Group prose goes to the bots
 * referenced anywhere, deduplicated in order, with @all adding its members.
 * Commands use only leading addresses. Without references the lead answers;
 * an unknown leading group address still refuses the whole message.
 */
export function recipientsOf(
  text: string,
  participants: readonly Participant[],
): readonly Participant[] | null {
  if (oneToOne(participants)) {
    return participants.slice(0, 1);
  }
  const { valid } = leadingMentions(text, participants, mentionAt);
  if (!valid) {
    return null;
  }
  const tokens = messageTokens(text, participants, mentionAt);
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
  return bodyOf(
    text,
    participants,
    leadingMentions(text, participants, mentionAt),
  );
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
  return namedBy(
    `${participant.label}\n${mentionOf(participant, participants).slice(1)}`,
    query,
  );
}

/** Whether `name` holds `query`, also while an input method writes its end. */
export function namedBy(name: string, query: string): boolean {
  const letters = fold(name);
  const alternative = unfinished(query);
  return (
    letters.includes(fold(query)) ||
    (alternative !== null && letters.includes(fold(alternative)))
  );
}

/**
 * The mention being typed at the caret, anywhere in the text, including
 * directly after Korean. Group choices omit bots already addressed; direct
 * references may repeat. A query ends at a line break or after a completed
 * name and whitespace that no longer name goes on with.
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
  const tokens = references(text, participants, draftMentionAt);
  const held = tokens.find(({ start, end }) => start < caret && caret <= end);
  const at = held?.start ?? text.lastIndexOf("@", caret - 1);
  if (
    at < 0 ||
    caret <= at ||
    chosenChats.in(text).some(({ start, end }) => start < at && at < end)
  ) {
    return null;
  }
  const token = held ?? draftMentionAt(text, at, participants);
  const query = text.slice(at + 1, caret);
  if (/[\n\r\u2028\u2029]/u.test(query)) {
    return null;
  }
  const others = tokens.filter((other) => other.start !== at);
  const everyone = others.some((other) => other.target === "all");
  const direct = oneToOne(participants);
  const left = participants.filter(
    (participant) =>
      direct ||
      (!others.some((other) => other.target === participant) &&
        (isGuest(participant) || !everyone)),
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
    (token !== null &&
      caret > token.end &&
      (/^\p{White_Space}*$/u.test(text.slice(token.end, caret)) ||
        found.length === 0)) ||
    (token === null && SPACE.test(query) && found.length === 0) ||
    (found.length === 0 && /[,!?;:，。！？、.]/u.test(query))
  ) {
    return null;
  }
  return { at, token, found };
}

/**
 * What to offer while a mention is typed at any caret position: matching
 * chat bots, then @all in groups, then other bots. Group choices omit bots
 * already addressed; direct references may repeat. Empty when none match,
 * or null in a one-to-one chat, where an unknown reference is just text.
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
 * mention and a separator. While typing, it replaces the resolved mention
 * or query before the caret, never consuming an unresolved suffix. Otherwise
 * the menu adds an address after existing leading mentions; @all replaces
 * those of members, keeping guests. Surrounding prose is preserved.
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
  if (typed !== null) {
    // Only replace an existing resolved token or the query before the
    // caret. Text already after a newly inserted @ is the user's prose.
    start = typed.at;
    end =
      caret === start + 1 ? caret : Math.max(typed.token?.end ?? caret, caret);
    const mention = mentionOf(target, participants);
    const rest = text.slice(end);
    const separator = rest === "" || !SPACE.test(rest.charAt(0)) ? " " : "";
    return {
      text: text.slice(0, start) + mention + separator + rest,
      caret: start + mention.length + (separator || rest.charAt(0)).length,
    };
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
