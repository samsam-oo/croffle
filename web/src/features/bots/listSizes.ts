/**
 * Pictures before a row of the chat list: one alone in a row with two lines,
 * `small` in one with a single line or under another chat, and each of a pair.
 */
export const LIST_SIZES = {
  list: "avatar-list",
  "list-small": "avatar-list-small",
  "list-pair": "avatar-list-pair",
  "list-pair-small": "avatar-list-pair-small",
} as const;

export type ListSize = keyof typeof LIST_SIZES;

export const isListSize = (size: string): size is ListSize =>
  size in LIST_SIZES;

export function listSize(large: boolean, paired: boolean): ListSize {
  if (paired) return large ? "list-pair" : "list-pair-small";
  return large ? "list" : "list-small";
}
