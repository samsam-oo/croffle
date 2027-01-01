import { navigate } from "../shell/navigation";

/** The DOM id Settings search jumps to. */
export const ARCHIVE_ID = "archived-chats";

/** Where the list of archived chats stood when a chat was opened from it. */
export interface ArchivePlace {
  readonly engineKey: string;
  readonly query: string;
  readonly body: boolean;
  readonly kind: string;
  readonly bot: string;
  readonly period: string;
  readonly sort: string;
  readonly page: number;
  /** The item opened, which gets the focus again. */
  readonly selectedKey: string;
}

/** For one way back only; a page opened after that starts anew. */
let kept: ArchivePlace | null = null;

export function keepArchivePlace(place: ArchivePlace | null) {
  kept = place;
}

export function archivePlace(engineKey: string): ArchivePlace | null {
  return kept?.engineKey === engineKey ? kept : null;
}

/** Opens the list of archived chats, as it was left. */
export function openArchive() {
  navigate("settings", ARCHIVE_ID);
}
