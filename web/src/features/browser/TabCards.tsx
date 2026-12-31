import { X } from "lucide-react";

import { particle, t } from "../../i18n";
import { Button, cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { TabIcon } from "./TabIcon";
import { BusyDot, type TabActions } from "./TabStrip";
import { tabLabel, tabName } from "./tabs";
import { Tool } from "./Tool";
import { useThumbnails } from "./useThumbnails";

/**
 * A phone's view of all tabs: a card for each with what it is called and,
 * where the service can tell, how it looks and which chat has it. A card shows
 * its tab.
 */
export function TabCards({
  tabs,
  pictured,
  bot,
  chatOf,
  held,
  canShow,
  reason,
  working,
  load,
  onShow,
  onClose,
  onDone,
}: TabActions & {
  /** The bot acts now. */
  readonly working: boolean;
  /** Gives a picture of the tab with this id. */
  readonly load: (tab: string) => Promise<Blob>;
  readonly onDone: () => void;
}) {
  const { drawn, attach } = useThumbnails(tabs, load);
  return (
    <ul
      aria-label={t("browser.tabs")}
      className="
        grid grid-cols-2 gap-3 p-1
        sm:grid-cols-4
      "
    >
      {tabs.map((tab) => {
        const { id } = tab;
        const current = tab === pictured;
        const name = tabName(tab);
        const chat = chatOf(tab);
        const usable = canShow || current;
        return (
          <li
            key={id ?? tab.index}
            className={cn(
              "relative flex min-w-0 flex-col rounded-xl bg-surface-raised",
              current && "ring-2 ring-foreground",
            )}
          >
            <div className="absolute inset-0 grid">
              <Button
                variant="ghost"
                aria-label={
                  chat !== null
                    ? tabLabel(tab, chat)
                    : tab.active && !held
                      ? `${name}, ${t("browser.botTab", { who: particle(bot.name, "이", "가") })}`
                      : name
                }
                aria-current={current || undefined}
                aria-disabled={!usable || undefined}
                title={usable ? undefined : t("browser.needsUpdate")}
                className="
                  rounded-xl
                  hover:bg-foreground/4
                  active:bg-foreground/8
                  aria-disabled:cursor-default
                "
                onClick={() => {
                  if (!usable) {
                    return;
                  }
                  if (!current) {
                    onShow(tab);
                  }
                  onDone();
                }}
              />
            </div>
            {/* What the card shows lies over its button without being in the
                way; only the button to close takes presses of its own. */}
            <div
              className="
                pointer-events-none relative flex min-h-10 min-w-0 items-center
                gap-2 pr-1 pl-3
                pointer-coarse:min-h-11 pointer-coarse:pr-0
              "
            >
              <TabIcon tab={tab} />
              <span className="min-w-0 flex-1 truncate text-sm font-medium">
                {name}
              </span>
              {tabs.length > 1 ? (
                <Tool
                  icon={X}
                  label={t("browser.closeTab", { tab: name })}
                  reason={reason}
                  className="pointer-events-auto"
                  onPress={() => {
                    onClose(tab);
                  }}
                />
              ) : null}
            </div>
            {/* The label lies under the picture, not on it: what is rounded off
                together shows a line of the one around the other. */}
            <div
              className="
                pointer-events-none relative m-1 mt-0 flex aspect-5/6 flex-col
              "
            >
              <div
                className={cn(
                  `
                    relative flex min-h-0 flex-1 items-center justify-center
                    overflow-hidden bg-background
                  `,
                  chat === null ? "rounded-lg" : "rounded-t-lg",
                )}
              >
                {id === null ? null : (
                  <canvas
                    ref={(canvas) =>
                      canvas === null ? undefined : attach(id, canvas)
                    }
                    aria-hidden="true"
                    className={cn(
                      `
                        absolute inset-0 h-full w-full object-cover
                        object-top-left
                      `,
                      !drawn.has(id) && "invisible",
                    )}
                  />
                )}
                {id !== null && drawn.has(id) ? null : <TabIcon tab={tab} />}
                {chat === null && tab.active && !held ? (
                  <span
                    className="
                      absolute bottom-2 flex items-center gap-1 rounded-full
                      bg-surface-raised px-2 py-1 text-xs font-medium shadow-md
                    "
                  >
                    <BotAvatar name={bot.name} botId={bot.id} size="sm" />
                    {working ? t("browser.working") : null}
                  </span>
                ) : null}
              </div>
              {chat === null ? null : (
                <div className="flex items-center gap-2 px-2 pt-2 pb-1 text-xs">
                  <BotAvatar name={bot.name} botId={bot.id} size="tile" />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium">{chat}</span>
                    {tab.busy ? (
                      <span
                        className="
                          flex items-center gap-1 text-muted-foreground
                        "
                      >
                        <BusyDot />
                        {t("browser.working")}
                      </span>
                    ) : null}
                  </span>
                </div>
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );
}
