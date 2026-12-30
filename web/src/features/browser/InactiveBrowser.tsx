import { RotateCw } from "lucide-react";
import type { RefObject } from "react";

import { t } from "../../i18n";
import { Button } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { ViewerNotice } from "../screen/Monitor";
import { ViewerContent, type ViewerProps } from "../screen/ViewerFrame";

/**
 * What the large view shows once the engine ended it because nobody used the
 * browser. It holds no connection: only `onRetry` leads to another one.
 */
export function InactiveBrowser({
  title,
  bot,
  onRetry,
  button,
}: Pick<ViewerProps, "title" | "onRetry"> & {
  /** Whose browser it is; null once the bot left the chat. */
  readonly bot: Bot | null;
  /** Gets the button, which can take the focus the live view had. */
  readonly button: RefObject<HTMLButtonElement | null>;
}) {
  return (
    <ViewerContent
      title={title}
      status={{ label: t("screen.resting"), tone: "idle" }}
      interactive={false}
      onExit={() => undefined}
    >
      <ViewerNotice
        icon={
          bot === null ? null : <BotAvatar name={bot.name} botId={bot.id} />
        }
        title={t("screen.idleBrowser")}
        action={
          <Button
            ref={button}
            variant="outline"
            size="sm"
            className="gap-2 rounded-full bg-background px-4 text-sm"
            onClick={onRetry}
          >
            <RotateCw aria-hidden="true" className="size-4" />
            {t("screen.reconnect")}
          </Button>
        }
      >
        {/* The time is the engine's `INACTIVE_AFTER`. */}
        <p role="status" className="max-w-full text-muted-foreground">
          {t("screen.idleBrowserWhy")}
        </p>
      </ViewerNotice>
    </ViewerContent>
  );
}
