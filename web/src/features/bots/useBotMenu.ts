import { MessageCirclePlus, Settings } from "lucide-react";
import { createContext, useCallback, useContext, type ReactNode } from "react";

import { t } from "../../i18n";
import { useQuickActions, type MenuEvent } from "../../ui";
import { navigate, newChatPage, ProfileContext } from "../shell/navigation";

/** Opens that menu for a bot's picture or name in a log; null for none. */
export const BotMenuContext = createContext<
  ((event: MenuEvent, botId: number) => void) | null
>(null);

/**
 * The quick actions of the user's own bots, wherever one is listed or named.
 * Render `menu` once and call `open` with what `useQuickActions` takes and
 * the bot's ID.
 */
export function useBotMenu(): {
  readonly open: (event: MenuEvent, botId: number) => void;
  readonly menu: ReactNode;
} {
  const profiles = useContext(ProfileContext);
  const { open: openActions, menu } = useQuickActions();
  const open = useCallback(
    (event: MenuEvent, botId: number) => {
      openActions(event, () => {
        const settings = {
          label: t("menu.botSettings"),
          icon: Settings,
          onSelect: () => {
            navigate("settings", `bot-settings/${String(botId)}`);
          },
        };
        if (!profiles?.online) return [settings];
        return [
          {
            label: t("menu.newChatWithBot"),
            icon: MessageCirclePlus,
            onSelect: () => {
              navigate("workspace", newChatPage([botId]));
            },
          },
          settings,
        ];
      });
    },
    [openActions, profiles],
  );
  return { open, menu };
}
