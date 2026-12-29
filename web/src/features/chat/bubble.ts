import { cn } from "../../ui";

/**
 * The look of a message's bubble, the user's own (`mine`) or another's, in
 * every kind of chat. Below `lg` the corners on the speaker's side are
 * tighter, but for the last one of a group of messages (`end`).
 */
export function bubble(mine: boolean, end: boolean): string {
  return cn(
    `
      max-w-full rounded-2xl px-3 py-2 text-lg leading-normal wrap-break-word
      whitespace-pre-wrap
      sm:text-base
      lg:rounded-xl lg:px-4 lg:text-sm lg:break-keep
    `,
    mine
      ? `
        bg-bubble-self text-bubble-self-foreground
        max-lg:rounded-tr-md
      `
      : `
        bg-bubble-other text-foreground
        max-lg:rounded-tl-md
      `,
    end ? null : mine ? "max-lg:rounded-br-md" : "max-lg:rounded-bl-md",
  );
}
