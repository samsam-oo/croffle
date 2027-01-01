import {
  Archive,
  Eye,
  EyeOff,
  FolderInput,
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
  readonly fork?: (() => void) | undefined;
  /** Asks for the folder it goes to; absent where there is none. */
  readonly move?: (() => void) | undefined;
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

/** An action by its name, for a menu that orders them its own way. */
type ChatAction = QuickAction & {
  readonly id: "rename" | "fork" | "move" | "pin" | "hide" | "archive";
};

export function chatActions(
  { pinned, hidden = false }: Pick<ChatRoom, "pinned" | "hidden">,
  { rename, fork, move, togglePin, relist, archive }: ChatActs,
): readonly ChatAction[] {
  return [
    { id: "rename", label: t("menu.rename"), icon: Pencil, onSelect: rename },
    ...(fork === undefined
      ? []
      : [
          {
            id: "fork" as const,
            label: t("menu.forkChat"),
            icon: GitFork,
            onSelect: fork,
          },
        ]),
    ...(move === undefined
      ? []
      : [
          {
            id: "move" as const,
            label: t("menu.moveToFolder"),
            icon: FolderInput,
            onSelect: move,
          },
        ]),
    // Pinning a hidden chat would show nowhere.
    ...(hidden
      ? []
      : [
          {
            id: "pin" as const,
            label: t(pinned ? "menu.unpin" : "menu.pin"),
            icon: pinned ? PinOff : Pin,
            onSelect: togglePin,
          },
        ]),
    ...(relist === undefined
      ? []
      : [
          {
            id: "hide" as const,
            label: t(hidden ? "menu.showInList" : "menu.hide"),
            icon: hidden ? Eye : EyeOff,
            onSelect: relist,
          },
        ]),
    {
      id: "archive",
      label: t("menu.archive"),
      icon: Archive,
      onSelect: archive,
    },
  ];
}
