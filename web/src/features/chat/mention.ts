/** A bot of a group chat that a message can be addressed to. */
export interface Participant {
  readonly id: number;
  readonly name: string;
}

/** Text that begins a message with a mention: `@` and a name or `#` ID. */
function claims(text: string, at: string): boolean {
  if (!text.startsWith(at)) {
    return false;
  }
  const next = text.charAt(at.length);
  return next === "" || /\s/u.test(next);
}

/**
 * How a message names `participant` at its start: `@Name`, or `@#ID` where
 * the name alone could mean someone else, as the engine takes the longest
 * participant name that matches exactly. That is when another participant
 * has the same name, or a longer one that starts with it and a space, or
 * the name itself reads as an ID.
 */
export function mentionOf(
  participant: Participant,
  participants: readonly Participant[],
): string {
  const { name } = participant;
  const ambiguous =
    name.startsWith("#") ||
    participants.some(
      (other) =>
        other.id !== participant.id &&
        (other.name === name || claims(other.name, name)),
    );
  return ambiguous ? `@#${participant.id.toString()}` : `@${name}`;
}

/**
 * The leading mention of `text` and the whitespace after it, the way the
 * engine reads one: `@#ID` of a participant, else `@` and the longest
 * participant name followed by whitespace or the end. Null when the text
 * names no participant.
 */
export function leadingMention(
  text: string,
  participants: readonly Participant[],
): { readonly id: number; readonly length: number } | null {
  if (!text.startsWith("@")) {
    return null;
  }
  const rest = text.slice(1);
  const numeric = /^#([0-9]+)(?=\s|$)/u.exec(rest);
  let found: { id: number; length: number } | null = null;
  if (numeric !== null) {
    const id = Number(numeric[1]);
    if (participants.some((participant) => participant.id === id)) {
      found = { id, length: 1 + numeric[0].length };
    }
  } else {
    for (const participant of participants) {
      if (
        participant.name !== "" &&
        claims(rest, participant.name) &&
        (found === null || participant.name.length + 1 > found.length)
      ) {
        found = { id: participant.id, length: participant.name.length + 1 };
      }
    }
  }
  if (found === null) {
    return null;
  }
  const space = /^\s*/u.exec(text.slice(found.length))?.[0] ?? "";
  return { id: found.id, length: found.length + space.length };
}

/**
 * The participant a message in a group goes to: the one its leading mention
 * names, else the lead, the first of `participants`. Null when it starts
 * with `@` but names no participant, which the engine refuses.
 */
export function recipientOf(
  text: string,
  participants: readonly Participant[],
): Participant | null {
  const trimmed = text.trimStart();
  if (!trimmed.startsWith("@")) {
    return participants[0] ?? null;
  }
  const mention = leadingMention(trimmed, participants);
  return (
    participants.find((participant) => participant.id === mention?.id) ?? null
  );
}

/**
 * Puts the mention of `participant` at the start of `text` followed by one
 * space, in place of a mention already there, so the message goes to them.
 */
export function addressTo(
  text: string,
  participant: Participant,
  participants: readonly Participant[],
): string {
  const trimmed = text.trimStart();
  const current = leadingMention(trimmed, participants);
  const rest = current === null ? trimmed : trimmed.slice(current.length);
  return `${mentionOf(participant, participants)} ${rest}`;
}
