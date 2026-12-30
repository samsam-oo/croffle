import type { PlainKey } from "../../i18n";
import { draftAddresses, oneToOne, type Participant } from "./mention";
import { VERBS } from "./text";

const NODE_COMMANDS = VERBS.map((verb) => `/${verb}` as const);
const LOCAL_COMMANDS = ["/context", "/compact"] as const;
const COMMANDS = [...LOCAL_COMMANDS, ...NODE_COMMANDS] as const;
export type Command = (typeof COMMANDS)[number];

export const descriptions: Readonly<Record<Command, PlainKey>> = {
  "/context": "composer.command.context",
  "/compact": "composer.command.compact",
  "/run": "composer.command.run",
  "/read": "composer.command.read",
  "/write": "composer.command.write",
  "/computer": "composer.command.computer",
};

export function isLocalCommand(
  text: string,
): text is (typeof LOCAL_COMMANDS)[number] {
  return LOCAL_COMMANDS.some((name) => name === text);
}

/** Only the first word, optionally addressed to one participant. */
export function commandSuggestions(
  text: string,
  participants: readonly Participant[] | undefined,
  local: boolean,
): readonly Command[] | null {
  const slash = text.lastIndexOf("/");
  if (slash < 0) {
    return null;
  }
  if (participants !== undefined && /^[ \t]*@/u.test(text)) {
    const { tokens, end, valid } = draftAddresses(text, participants);
    if (
      !valid ||
      tokens.length !== 1 ||
      tokens[0]?.target === "all" ||
      (oneToOne(participants) && tokens[0]?.target !== participants[0]) ||
      end >= slash ||
      !/^[ \t]+$/u.test(text.slice(end, slash))
    ) {
      return null;
    }
    // The app's own commands take no mention.
    local = false;
  } else if (!/^[ \t]*$/u.test(text.slice(0, slash))) {
    return null;
  }
  const prefix = text.slice(slash);
  const options: readonly Command[] = local ? COMMANDS : NODE_COMMANDS;
  const matches = options.filter((name) => name.startsWith(prefix));
  return matches.length === 0 ? null : matches;
}

/** Node commands need arguments; local commands are ready for Enter. */
export function completeCommand(text: string, name: Command): string {
  const space = isLocalCommand(name) ? "" : " ";
  return text.slice(0, text.lastIndexOf("/")) + name + space;
}
