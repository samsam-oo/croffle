import { useEffect, useRef, useState, type RefObject } from "react";

import { Button, cn } from "../../ui";
import type { Engine } from "../connection";
import { useMessageImages } from "./images";
import { ImageViewer, Missing } from "./ImageViewer";
import { imagesLabel } from "./text";

/** Whether `target` is in the log's view or within one view of it. */
function useNear(target: RefObject<HTMLElement | null>): boolean {
  const [near, setNear] = useState(
    () => typeof IntersectionObserver === "undefined",
  );
  useEffect(() => {
    const element = target.current;
    if (element === null || typeof IntersectionObserver === "undefined") {
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        setNear(entries.at(-1)?.isIntersecting === true);
      },
      { root: element.closest('[role="log"]'), rootMargin: "100% 0px" },
    );
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [target]);
  return near;
}

/**
 * The images of one chat message, in order: one alone keeps its shape, more
 * make a grid of square tiles. Each opens over the dimmed page, with the way
 * to the others. Their room is taken before they load, so the log never moves
 * as they come in, and those far out of view are not kept in memory.
 */
export function ImageGallery({
  engine,
  cursor,
  count,
  linked = false,
}: {
  readonly engine: Pick<Engine, "key" | "log">;
  /** The event the images were logged with. */
  readonly cursor: bigint;
  /** How many there are, at least one. */
  readonly count: number;
  /** Marks the message a link just opened. */
  readonly linked?: boolean;
}) {
  const group = useRef<HTMLDivElement>(null);
  const tiles = useRef<(HTMLButtonElement | null)[]>([]);
  const [open, setOpen] = useState(false);
  const [shown, setShown] = useState(0);
  const near = useNear(group);
  const { urls, retry } = useMessageImages(engine, cursor, count, near || open);
  const alone = count === 1;

  return (
    <>
      <div
        ref={group}
        role="group"
        aria-label={imagesLabel(count)}
        aria-current={linked || undefined}
        tabIndex={linked ? -1 : undefined}
        data-slot="message-images"
        className={cn(
          "max-w-full rounded-xl",
          alone
            ? "flex"
            : count === 2 || count === 4
              ? "grid image-grid grid-cols-2 gap-1"
              : "grid image-grid grid-cols-3 gap-1",
          linked &&
            `
              ring-2 ring-primary ring-offset-2 ring-offset-background
              focus-visible:outline-none
            `,
        )}
      >
        {Array.from({ length: count }, (_, index) => {
          const image = urls.get(index);
          const label = String(index + 1);
          return (
            <Button
              key={index}
              ref={(element) => {
                tiles.current[index] = element;
              }}
              variant="ghost"
              aria-label={
                image === null ? `Retry image ${label}` : `Open image ${label}`
              }
              onClick={() => {
                if (image === null) {
                  retry(index);
                } else {
                  setShown(index);
                  setOpen(true);
                }
              }}
              className={cn(
                "overflow-hidden rounded-xl bg-muted p-0",
                alone ? "max-w-full" : "w-full",
              )}
            >
              {typeof image === "string" ? (
                <img
                  src={image}
                  alt=""
                  className={cn(
                    "object-cover",
                    alone
                      ? "image-alone max-w-full min-w-24"
                      : "aspect-square w-full",
                  )}
                />
              ) : (
                <span
                  className={cn(
                    `
                      flex aspect-square flex-col items-center justify-center
                      gap-1 text-xs
                    `,
                    alone ? "image-alone max-w-full" : "w-full",
                  )}
                >
                  <Missing failed={image === null} />
                </span>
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
        url={urls.get(shown)}
        onRetry={() => {
          retry(shown);
        }}
        alone="Image"
        description={
          alone ? "The image of this message" : "The images of this message"
        }
        onReturnFocus={() => {
          tiles.current[shown]?.focus();
        }}
      />
    </>
  );
}
