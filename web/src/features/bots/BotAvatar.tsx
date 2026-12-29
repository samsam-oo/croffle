import { useRef } from "react";
import { cn } from "../../ui";
import { botFigure } from "./botFigure";
import { useBotPhoto } from "./BotPhotos";
import { useBitmap } from "./figureBitmap";

/**
 * A bot's own photo when available, otherwise its name's own pastry.
 * The bot name is rendered separately as text.
 */
export function BotAvatar({
  name,
  botId,
  photo: override,
  size = "md",
}: {
  readonly name: string;
  /** Only the paired user's own bot, never a remote room member's ID. */
  readonly botId?: number | undefined;
  /** Only an inline JPEG from the paired engine or the profile editor. */
  readonly photo?: string;
  /** `thread` stands beside a message, `header` above the chat. */
  readonly size?: "sm" | "md" | "lg" | "xl" | "thread" | "header";
}) {
  const target = useRef<HTMLSpanElement>(null);
  const cached = useBotPhoto(
    override === undefined ? botId : undefined,
    target,
  );
  const photo = override ?? cached;
  const drawn = photo === "";
  const src = useBitmap(
    drawn
      ? botFigure(
          name,
          size === "sm" ? "low" : size === "xl" ? "high" : "medium",
        )
      : `data:image/jpeg;base64,${photo}`,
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
        size === "md" && "h-8 w-8",
        size === "lg" && "h-10 w-10",
        size === "xl" && "h-20 w-20",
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
