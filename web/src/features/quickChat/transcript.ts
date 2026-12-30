import type { Item } from "../chat/timeline";

/** Only conversation, never tool inputs, outcomes, or internal log notes. */
export type TranscriptItem = Extract<
  Item,
  {
    readonly type:
      "user" | "reply" | "import_user" | "import_assistant" | "images";
  }
>;

export function transcriptItems(
  items: readonly Item[],
): readonly TranscriptItem[] {
  return items.filter((item): item is TranscriptItem => {
    switch (item.type) {
      case "user":
        return (
          !item.command &&
          (item.text.trim() !== "" || item.images > 0 || item.files > 0)
        );
      case "reply":
        return item.text.trim() !== "" || item.state !== "done";
      case "import_user":
      case "import_assistant":
        return item.text.trim() !== "" || item.images > 0;
      case "images":
        return true;
      default:
        return false;
    }
  });
}
