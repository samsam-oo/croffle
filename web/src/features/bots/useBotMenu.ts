import { MessageCirclePlus, Settings, UserRound } from "lucide-react";
import { useCallback, useContext, type ReactNode } from "react";

import { t } from "../../i18n";
import { useQuickActions, type MenuEvent, type QuickAction } from "../../ui";
import { navigate, newChatPage, ProfileContext } from "../shell/navigation";

/**
 * The quick actions of the user's own bots, wherever one is listed or named.
 * Render `menu` once and call `open` with what `useQuickActions` takes and
 * the bot's ID, and `more` that can be done where it is named.
 */
export function useBotMenu(): {
  readonly open: (
    event: MenuEvent,
    botId: number,
    more?: readonly QuickAction[],
  ) => void;
  readonly menu: ReactNode;
} {
  const profiles = useContext(ProfileContext);
  const { open: openActions, menu } = useQuickActions();
  const open = useCallback(
    (event: MenuEvent, botId: number, more: readonly QuickAction[] = []) => {
      openActions(event, () => {
        const settings = {
          label: t("menu.botSettings"),
          icon: Settings,
          onSelect: () => {
            navigate("settings", `bot-settings/${String(botId)}`);
          },
        };
        if (!profiles?.online) return [settings, ...more];
        return [
          {
            label: t("menu.openProfile"),
            icon: UserRound,
            onSelect: () => {
              profiles.show(botId);
            },
          },
          settings,
          {
            label: t("menu.newChatWithBot"),
            icon: MessageCirclePlus,
            onSelect: () => {
              navigate("workspace", newChatPage([botId]));
            },
          },
          ...more,
        ];
      });
    },
    [openActions, profiles],
  );
  return { open, menu };
}
