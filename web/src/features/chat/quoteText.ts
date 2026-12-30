import { oneLine, plainPreview } from "../roster/summary";

/** The start of a message for a quote: on one line, without Markdown marks. */
export function quoteText(text: string): string {
  return oneLine(plainPreview(text));
}
