import { useRef } from "react";
import { cn } from "../../ui";
import { botFigure } from "./botFigure";
import { useBotPicture } from "./BotPictures";
import { useBitmap } from "./figureBitmap";

/**
 * A bot's own photo when available, otherwise its name's own pastry with what
 * its look changes. The bot name is rendered separately as text.
 */
export function BotAvatar({
  name,
  botId,
  photo,
  look,
  size = "md",
}: {
  readonly name: string;
  /** Only the paired user's own bot, never a remote room member's ID. */
  readonly botId?: number | undefined;
  /**
   * Only an inline JPEG from the paired engine or the profile editor. With
   * this or `look`, the avatar shows just these and not the bot's own.
   */
  readonly photo?: string;
  readonly look?: string;
  /**
   * `tile` has a word below it in a choice, `thread` stands beside a message,
   * `header` above the chat, `row` before an item of the Inbox.
   */
  readonly size?:
    "sm" | "tile" | "md" | "lg" | "xl" | "thread" | "header" | "row";
}) {
  const target = useRef<HTMLSpanElement>(null);
  const own = useBotPicture(
    photo === undefined && look === undefined ? botId : undefined,
    target,
  );
  const picture = photo ?? own.photo;
  const drawn = picture === "";
  const src = useBitmap(
    drawn
      ? botFigure(
          name,
          size === "sm" ? "low" : size === "xl" ? "high" : "medium",
          look ?? own.look,
        )
      : `data:image/jpeg;base64,${picture}`,
    // The largest stands alone on a page that rests.
    drawn && size !== "xl" ? size : undefined,
  );
  return (
    <span
      ref={target}
      aria-hidden="true"
      className={cn(
        "flex shrink-0 select-none",
        !drawn && "overflow-hidden rounded-full",
        size === "sm" && "h-5 w-5",
        size === "tile" && "h-6 w-6",
        size === "md" && "h-8 w-8",
        size === "lg" && "h-10 w-10",
        size === "xl" && "h-20 w-20",
        size === "row" && "avatar-row",
        size === "thread" &&
          `
            h-8 w-8
            lg:h-6 lg:w-6
          `,
        size === "header" &&
          `
            h-8 w-8
            sm:h-10 sm:w-10
            lg:h-6 lg:w-6
          `,
      )}
    >
      {/* The row or button around it is what a press or a drag is for. */}
      <img
        alt=""
        src={src}
        className="pointer-events-none h-full w-full object-cover"
      />
    </span>
  );
}
