import {
  Archive,
  Eye,
  EyeOff,
  GitFork,
  Pencil,
  Pin,
  PinOff,
} from "lucide-react";

import type { ChatRoom, Engine } from "../connection";
import { t } from "../../i18n";
import type { QuickAction } from "../../ui";

/** What the menus of a chat do, on its row and in its header alike. */
interface ChatActs {
  readonly rename: () => void;
  /** Absent where the chat cannot be forked; see `canFork`. */
  readonly fork: (() => void) | undefined;
  readonly togglePin: () => void;
  /** Hides the chat from the list or shows it there; absent while it cannot. */
  readonly relist: (() => void) | undefined;
  readonly archive: () => void;
}

/** Whether all of `chat` can be copied: it has something to copy. */
export function canFork(
  chat: ChatRoom,
  { branches }: Pick<Engine, "branches">,
): boolean {
  return (
    branches !== undefined &&
    branches !== null &&
    chat.connected !== true &&
    chat.room === undefined &&
    chat.activity > 0
  );
}

export function chatActions(
  { pinned, hidden = false }: Pick<ChatRoom, "pinned" | "hidden">,
  { rename, fork, togglePin, relist, archive }: ChatActs,
): readonly QuickAction[] {
  return [
    { label: t("menu.rename"), icon: Pencil, onSelect: rename },
    ...(fork === undefined
      ? []
      : [{ label: t("menu.forkChat"), icon: GitFork, onSelect: fork }]),
    // Pinning a hidden chat would show nowhere.
    ...(hidden
      ? []
      : [
          {
            label: t(pinned ? "menu.unpin" : "menu.pin"),
            icon: pinned ? PinOff : Pin,
            onSelect: togglePin,
          },
        ]),
    ...(relist === undefined
      ? []
      : [
          {
            label: t(hidden ? "menu.showInList" : "menu.hide"),
            icon: hidden ? Eye : EyeOff,
            onSelect: relist,
          },
        ]),
    { label: t("menu.archive"), icon: Archive, onSelect: archive },
  ];
}
