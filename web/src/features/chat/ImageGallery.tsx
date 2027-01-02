import { useRef, useState } from "react";

import { useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { isPendingId, type Engine, type SentImage } from "../connection";
import { useMessageImages } from "./images";
import { ImageViewer, Missing } from "./ImageViewer";
import type { MessageMenuEvent } from "./MessageText";
import { imagesLabel } from "./text";
import { Thumbnail } from "./Thumbnail";
import { useNear } from "./useNear";

/**
 * The images of one chat message, in order: one alone keeps its shape, more
 * make a grid of square tiles. Each opens over the dimmed page, with the way
 * to the others. Their room is taken before they load, so the log never moves
 * as they come in, and those far out of view are not kept in memory. A tile
 * shows a small copy (see `Thumbnail`), the viewer the picture itself. A
 * message sent from this page shows its own copies (`previews`), also once it
 * has an event, instead of loading what is already in sight.
 */
export function ImageGallery({
  engine,
  cursor,
  count,
  previews,
  linked = false,
  small = false,
  onRetry,
  onQuickActions,
}: {
  readonly engine: Pick<Engine, "key" | "log">;
  /** The event the images were logged with, or the pending message's ID. */
  readonly cursor: bigint;
  /** How many there are, at least one. */
  readonly count: number;
  /** Read as it first shows only. */
  readonly previews?: readonly SentImage[] | undefined;
  /** Marks the message a link just opened. */
  readonly linked?: boolean;
  /** As little tiles in a row, such as below an answered question. */
  readonly small?: boolean;
  /** Told before one that could not be loaded is asked for again. */
  readonly onRetry?: (() => void) | undefined;
  /** For a message of images alone, whose menu each of them opens. */
  readonly onQuickActions?: ((event: MessageMenuEvent) => void) | undefined;
}) {
  const t = useT();
  const group = useRef<HTMLDivElement>(null);
  const tiles = useRef<(HTMLButtonElement | null)[]>([]);
  const [open, setOpen] = useState(false);
  const [shown, setShown] = useState(0);
  const near = useNear(group);
  const [own, setOwn] = useState(previews);
  if (own !== undefined && near === false && !open && !isPendingId(cursor)) {
    setOwn(undefined);
  }
  const loaded = useMessageImages(
    engine,
    cursor,
    count,
    own === undefined && (near === true || open),
  );
  const retry = (index: number) => {
    onRetry?.();
    loaded.retry(index);
  };
  const imageOf = (index: number) =>
    own === undefined ? loaded.images.get(index) : own[index];
  const shownImage = imageOf(shown);
  const alone = count === 1 && !small;

  return (
    <>
      <div
        ref={group}
        role="group"
        aria-label={imagesLabel(count)}
        aria-current={linked || undefined}
        tabIndex={-1}
        data-slot="message-images"
        className={cn(
          `
            max-w-full rounded-xl transition-shadow duration-300
            focus-visible:outline-none
          `,
          small
            ? "flex flex-wrap gap-2"
            : alone
              ? "flex"
              : count === 2 || count === 4
                ? "grid image-grid grid-cols-2 gap-1"
                : "grid image-grid grid-cols-3 gap-1",
          linked && "ring-2 ring-primary ring-offset-2 ring-offset-background",
        )}
      >
        {Array.from({ length: count }, (_, index) => {
          const image = imageOf(index);
          const missing = (
            <span
              className={cn(
                `
                  flex aspect-square flex-col items-center justify-center gap-1
                  text-xs
                `,
                small
                  ? "picture-tile"
                  : alone
                    ? "image-alone max-w-full"
                    : "w-full",
              )}
            >
              <Missing failed={image === null} />
            </span>
          );
          const number = String(index + 1);
          return (
            <Button
              key={index}
              ref={(element) => {
                tiles.current[index] = element;
              }}
              variant="ghost"
              aria-label={t(
                image === null ? "chat.images.retry" : "chat.images.open",
                { number },
              )}
              aria-keyshortcuts={
                onQuickActions === undefined ? undefined : "Shift+F10"
              }
              onPointerDown={onQuickActions}
              onTouchStart={onQuickActions}
              onContextMenu={onQuickActions}
              onKeyDown={onQuickActions}
              onClick={() => {
                if (image === null) {
                  retry(index);
                } else {
                  setShown(index);
                  setOpen(true);
                }
              }}
              className={cn(
                "relative overflow-hidden rounded-xl bg-muted p-0",
                small || alone ? "max-w-full" : "w-full",
              )}
            >
              {image === null || image === undefined ? (
                missing
              ) : (
                <Thumbnail
                  image={image}
                  className={cn(
                    "object-cover",
                    small
                      ? "picture-tile"
                      : alone
                        ? "image-alone max-w-full min-w-24"
                        : "aspect-square w-full",
                  )}
                >
                  {missing}
                </Thumbnail>
              )}
            </Button>
          );
        })}
      </div>
      <ImageViewer
        open={open}
        onOpenChange={setOpen}
        index={shown}
        count={count}
        onIndexChange={setShown}
        url={shownImage === null ? null : shownImage?.url}
        onRetry={() => {
          retry(shown);
        }}
        alone={t("chat.images.only")}
        description={t(
          alone ? "chat.images.descriptionOne" : "chat.images.description",
        )}
        onReturnFocus={() => {
          tiles.current[shown]?.focus();
        }}
      />
    </>
  );
}
