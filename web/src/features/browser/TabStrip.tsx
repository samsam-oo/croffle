import { Plus, X } from "lucide-react";
import { useEffect, useRef } from "react";

import { particle, t } from "../../i18n";
import { Button, cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import type { BrowserTab } from "./session";
import { TabIcon } from "./TabIcon";
import { tabName } from "./tabs";
import { Tool } from "./Tool";

/** What the user can do with the tabs, alike in a row and on cards. */
export interface TabActions {
  readonly tabs: readonly BrowserTab[];
  /** The tab in the picture, or the one that is about to be. */
  readonly pictured: BrowserTab | undefined;
  readonly bot: Bot;
  /** The user has control, so it is not the bot that is in the active tab. */
  readonly held: boolean;
  /** Another tab can be shown; else they only say what is open. */
  readonly canShow: boolean;
  /** Why tabs can be neither closed nor opened; null when they can. */
  readonly reason: string | null;
  readonly onShow: (tab: BrowserTab) => void;
  readonly onClose: (tab: BrowserTab) => void;
}

/** The browser's tabs beside each other, and the button for another one. */
export function TabStrip({
  tabs,
  pictured,
  bot,
  held,
  canShow,
  reason,
  entering,
  onShow,
  onClose,
  onNew,
}: TabActions & {
  /** The address for a new tab is being entered. */
  readonly entering: boolean;
  readonly onNew: () => void;
}) {
  const shown = useRef<HTMLDivElement>(null);
  const place = pictured === undefined ? -1 : tabs.indexOf(pictured);

  useEffect(() => {
    const element = shown.current;
    if (
      place >= 0 &&
      element !== null &&
      typeof element.scrollIntoView === "function"
    ) {
      element.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [place]);

  return (
    <div className="flex min-w-0 flex-1 items-center gap-1">
      <div
        role="group"
        aria-label={t("browser.tabs")}
        // Room for the outline of a focused tab, which scrolling cuts off.
        className="-m-1 flex min-w-0 browser-tabs gap-1 p-1"
      >
        {tabs.map((tab) => {
          const current = tab === pictured;
          const name = tabName(tab);
          return (
            <div
              key={tab.id ?? tab.index}
              ref={current ? shown : undefined}
              data-shown={current}
              className={cn(
                "flex browser-tab items-center rounded-lg",
                current && "bg-background",
              )}
            >
              <Button
                variant="ghost"
                size="sm"
                aria-current={current || undefined}
                aria-disabled={(!canShow && !current) || undefined}
                title={canShow || current ? name : t("browser.needsUpdate")}
                className={cn(
                  `
                    min-w-0 flex-1 justify-start gap-2 rounded-lg px-2 text-sm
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
                  if (canShow && !current) {
                    onShow(tab);
                  }
                }}
              >
                <TabIcon tab={tab} />
                <span className="min-w-0 flex-1 truncate text-left">
                  {name}
                </span>
                {tab.active && !held ? <BotMark bot={bot} /> : null}
              </Button>
              {current && tabs.length > 1 ? (
                <Tool
                  icon={X}
                  label={t("browser.closeTab", { tab: name })}
                  reason={reason}
                  onPress={() => {
                    onClose(tab);
                  }}
                />
              ) : null}
            </div>
          );
        })}
      </div>
      <Tool
        icon={Plus}
        label={t("browser.newTab")}
        reason={reason}
        pressed={entering}
        strong={held}
        onPress={onNew}
      />
    </div>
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
