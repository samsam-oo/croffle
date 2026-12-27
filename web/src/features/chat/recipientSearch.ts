import type { Bot } from "../connection";
import { searchKey } from "../roster/TreeDialogModel";
import type { FriendRecipient } from "./recipients";

/** A handle alone addresses a person. Only a following bot name targets their bots. */
export function searchRecipients(
  query: string,
  friends: readonly FriendRecipient[],
  bots: readonly Bot[],
  labels: ReadonlyMap<number, string>,
): {
  readonly people: readonly FriendRecipient[];
  readonly mine: readonly Bot[];
  readonly received: readonly FriendRecipient[];
} {
  const key = searchKey(query);
  if (key === "" || key === "@") {
    const people: FriendRecipient[] = [];
    const received: FriendRecipient[] = [];
    for (const choice of friends) {
      if (choice.bot === null) people.push(choice);
      else if (key === "") received.push(choice);
    }
    return { people, mine: key === "" ? bots : [], received };
  }

  const local = key.startsWith("@");
  const byHandle = local || /^[^\s@]+@/u.test(key);
  const term = local ? key.slice(1) : key;
  const separator = byHandle ? term.search(/\s/u) : -1;
  if (separator !== -1) {
    const owner = term.slice(0, separator);
    const name = term.slice(separator).trimStart();
    const received = friends.filter(
      ({ bot, friend, label }) =>
        bot !== null &&
        searchKey(friend.username) === owner &&
        searchKey(label).includes(name),
    );
    return { people: [], mine: [], received };
  }

  const mine = byHandle
    ? []
    : bots.filter((bot) =>
        searchKey(labels.get(bot.id) ?? bot.name).includes(key),
      );
  const received: FriendRecipient[] = [];
  const people: FriendRecipient[] = [];
  const exactNames: FriendRecipient[] = [];
  const prefixes: FriendRecipient[] = [];
  const substrings: FriendRecipient[] = [];
  for (const choice of friends) {
    if (choice.bot !== null) {
      if (!byHandle && searchKey(choice.label).includes(key))
        received.push(choice);
      continue;
    }
    const handle = searchKey(choice.friend.username);
    const name = byHandle ? "" : searchKey(choice.friend.name);
    if (handle === term) people.push(choice);
    else if (name === term) exactNames.push(choice);
    else if (handle.startsWith(term) || name.startsWith(term))
      prefixes.push(choice);
    else if (!byHandle && (handle.includes(term) || name.includes(term)))
      substrings.push(choice);
  }
  people.push(...exactNames, ...prefixes, ...substrings);
  return { people, mine, received };
}
