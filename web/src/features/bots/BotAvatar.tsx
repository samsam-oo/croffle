import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { cn } from "../../ui";
import { isListSize, LIST_SIZES, type ListSize } from "./listSizes";
import { botFigure, figureWords } from "./botFigure";
import { useBotPicture } from "./BotPictures";
import { useBitmap, type BitmapSize } from "./figureBitmap";
import { LiveFigure } from "./LiveFigure";
import type { Mood } from "./mood";
import { mayStir } from "./stage";

/** A drawn figure as last rendered. */
interface Shown {
  readonly words: string;
  readonly mood: Mood;
  /** The mood its still picture had last, from which it is to change. */
  readonly from: Mood;
  /** As elements, also while it comes to rest or just changes its mood. */
  readonly live: boolean;
}

/** So small that all but the eyes is left out. */
const LOW: ReadonlySet<string> = new Set([
  "sm",
  "list-small",
  "list-pair",
  "list-pair-small",
]);

/**
 * A bot's own photo when available, otherwise its name's own pastry with what
 * its look changes. The bot name is rendered separately as text.
 *
 * Keep it mounted in its place while `mood` or `alive` change: then whatever
 * it shows turns into the next, also from and to its still picture.
 */
export function BotAvatar({
  name,
  botId,
  mood = "idle",
  alive = false,
  photo,
  look,
  size = "md",
}: {
  readonly name: string;
  /** Only the paired user's own bot, never a remote room member's ID. */
  readonly botId?: number | undefined;
  /** What the drawn face shows, and whether it moves; a photo does neither. */
  readonly mood?: Mood;
  /** Only for a bot that has something to do: each is a hundred elements. */
  readonly alive?: boolean;
  /**
   * Only an inline JPEG from the paired engine or the profile editor. With
   * this or `look`, the avatar shows just these and not the bot's own.
   */
  readonly photo?: string;
  readonly look?: string;
  /**
   * `tile` has a word beside or below it, `thread` stands beside a message,
   * `header` above the chat, `row` before an item of the Inbox; see
   * `ListSize` for the others.
   */
  readonly size?:
    "sm" | "tile" | "md" | "lg" | "xl" | "thread" | "header" | "row" | ListSize;
}) {
  const target = useRef<HTMLSpanElement>(null);
  const own = useBotPicture(
    photo === undefined && look === undefined ? botId : undefined,
    target,
  );
  const picture = photo ?? own.photo;
  const drawn = picture === "";
  const detail = LOW.has(size) ? "low" : size === "xl" ? "high" : "medium";
  // Beside a message nothing moves, not even into another mood.
  const calm = size === "thread" || size === "tile";
  const parts = look ?? own.look;
  const words = figureWords(name, parts);
  const [last, setShown] = useState<Shown>({
    words,
    mood,
    from: mood,
    live: alive,
  });
  let shown = last;
  if (last.words !== words || last.mood !== mood || (alive && !last.live)) {
    const before = last.words === words && drawn ? last.mood : mood;
    shown = {
      words,
      mood,
      from: last.live ? last.from : before,
      live: alive || last.live,
    };
    setShown(shown);
  }
  // A still picture comes alive for as long as it changes its mood.
  useLayoutEffect(() => {
    if (shown.live || shown.from === shown.mood || !drawn) return;
    const stirs = !calm && target.current !== null && mayStir(target.current);
    setShown((now) =>
      now === shown
        ? stirs
          ? { ...now, live: true }
          : { ...now, from: now.mood }
        : now,
    );
  }, [shown, drawn, calm]);
  const still = useRef<HTMLImageElement>(null);
  const onStill = useCallback(() => {
    setShown((now) => ({ ...now, from: now.mood, live: false }));
  }, []);
  const lives = drawn && shown.live;
  return (
    <span
      ref={target}
      aria-hidden="true"
      className={cn(
        "flex shrink-0 select-none",
        !drawn && "overflow-hidden rounded-full",
        lives && !alive && "relative",
        size === "sm" && "h-5 w-5",
        size === "tile" && "h-6 w-6",
        size === "md" && "h-8 w-8",
        size === "lg" && "h-10 w-10",
        size === "xl" && "h-20 w-20",
        size === "row" && "avatar-row",
        isListSize(size) && LIST_SIZES[size],
        size === "thread" &&
          `
            h-8 w-8
            lg:h-6 lg:w-6
          `,
        size === "header" &&
          `
            h-8 w-8
            lg:h-6 lg:w-6
          `,
      )}
    >
      {lives && (
        <LiveFigure
          words={words}
          detail={detail}
          mood={mood}
          from={shown.from}
          still={alive ? undefined : still}
          onStill={onStill}
        />
      )}
      {!(lives && alive) && (
        <Still
          image={still}
          src={
            drawn
              ? botFigure(name, detail, parts, mood)
              : `data:image/jpeg;base64,${picture}`
          }
          size={drawn ? size : undefined}
          waits={lives}
        />
      )}
    </span>
  );
}

function Still({
  image,
  src,
  size,
  waits,
}: {
  readonly image: RefObject<HTMLImageElement | null>;
  readonly src: string;
  readonly size: BitmapSize | undefined;
  /** Gets ready out of sight while the live figure comes to rest. */
  readonly waits: boolean;
}) {
  // The row or button around it is what a press or a drag is for.
  return (
    <img
      ref={image}
      alt=""
      src={useBitmap(src, size)}
      className={cn(
        "pointer-events-none h-full w-full object-cover",
        waits && "invisible absolute inset-0",
      )}
    />
  );
}
