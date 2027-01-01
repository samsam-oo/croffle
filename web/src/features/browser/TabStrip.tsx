import { X } from "lucide-react";
import { useEffect, useRef } from "react";

import { particle, t } from "../../i18n";
import { Button, cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { useViewerCover } from "../screen/ViewerFrame";
import type { BrowserTab } from "./session";
import { TabIcon } from "./TabIcon";
import { tabLabel, tabName } from "./tabs";
import { Tool } from "./Tool";

/** What the user can do with the tabs, alike in a row and on cards. */
export interface TabActions {
  readonly tabs: readonly BrowserTab[];
  /** The tab in the picture, or the one that is about to be. */
  readonly pictured: BrowserTab | undefined;
  readonly bot: Bot;
  /** The chat that has a tab, by its title or else its bot; null for none. */
  readonly chatOf: (tab: BrowserTab) => string | null;
  /** The user has control, so it is not the bot that is in the active tab. */
  readonly held: boolean;
  /** Another tab can be shown; else they only say what is open. */
  readonly canShow: boolean;
  /** Why tabs can be neither closed nor opened; null when they can. */
  readonly reason: string | null;
  readonly onShow: (tab: BrowserTab) => void;
  readonly onClose: (tab: BrowserTab) => void;
}

/**
 * The browser's tabs beside each other, in the one row of the window's tabs,
 * which scrolls. None is the current one while the work is in front.
 */
export function TabStrip({
  tabs,
  pictured,
  bot,
  chatOf,
  ownChat,
  held,
  canShow,
  reason,
  onShow,
  onClose,
}: TabActions & {
  /** The chat the window is with, which its own tabs need not name. */
  readonly ownChat: string;
}) {
  const { covered, uncover } = useViewerCover();
  const shown = useRef<HTMLDivElement>(null);
  const place = pictured === undefined ? -1 : tabs.indexOf(pictured);

  useEffect(() => {
    const element = shown.current;
    if (
      place >= 0 &&
      !covered &&
      element !== null &&
      typeof element.scrollIntoView === "function"
    ) {
      element.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [place, covered]);

  return (
    <div
      role="group"
      aria-label={t("browser.tabs")}
      className="flex shrink-0 items-stretch"
    >
      {tabs.map((tab) => {
        const pictures = tab === pictured;
        const current = pictures && !covered;
        const name = tabName(tab);
        const chat = chatOf(tab);
        const usable = canShow || pictures;
        return (
          <div
            key={tab.id ?? tab.index}
            ref={pictures ? shown : undefined}
            data-shown={current}
            className="flex window-tab items-stretch"
          >
            <Button
              variant="ghost"
              size="sm"
              aria-current={current || undefined}
              aria-disabled={!usable || undefined}
              aria-label={chat === null ? undefined : tabLabel(tab, chat)}
              title={
                !usable
                  ? t("browser.needsUpdate")
                  : chat === null
                    ? name
                    : tabLabel(tab, chat)
              }
              className={cn(
                `
                  min-w-0 flex-1 justify-start gap-2 window-tab-fill px-3
                  text-sm
                  aria-disabled:cursor-default
                `,
                current
                  ? `
                    text-foreground
                    hover:bg-transparent
                    active:bg-transparent
                  `
                  : `
                    font-normal
                    hover:bg-foreground/8
                    active:bg-foreground/12
                    aria-disabled:hover:bg-transparent
                    aria-disabled:hover:text-muted-foreground
                    aria-disabled:active:bg-transparent
                  `,
              )}
              onClick={() => {
                if (!usable) {
                  return;
                }
                if (!pictures) {
                  onShow(tab);
                }
                uncover();
              }}
            >
              <TabIcon tab={tab} />
              <span className="min-w-0 truncate">{name}</span>
              {tab.busy && chat !== null ? <BusyDot /> : null}
              {chat === null || tab.chat === ownChat ? null : (
                <span
                  className="
                    max-w-24 min-w-0 shrink truncate font-normal
                    text-muted-foreground
                  "
                >
                  {chat}
                </span>
              )}
              {tab.active && !held && chat === null ? (
                <BotMark bot={bot} />
              ) : null}
            </Button>
            {current && tabs.length > 1 ? (
              <span className="flex items-center pr-1">
                <Tool
                  icon={X}
                  label={t("browser.closeTab", { tab: name })}
                  reason={reason}
                  onPress={() => {
                    onClose(tab);
                  }}
                />
              </span>
            ) : null}
          </div>
        );
      })}
    </div>
  );
}

/** Says that the bot acts in a tab now, next to words for it. */
export function BusyDot() {
  return (
    <span
      aria-hidden="true"
      className="h-2 w-2 shrink-0 rounded-full bg-working"
    />
  );
}

/** The bot's face where it works. */
function BotMark({ bot }: { readonly bot: Bot }) {
  return (
    <>
      <BotAvatar name={bot.name} botId={bot.id} size="sm" />
      <span className="sr-only">
        {t("browser.botTab", { who: particle(bot.name, "이", "가") })}
      </span>
    </>
  );
}
