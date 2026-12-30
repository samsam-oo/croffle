import {
  ChevronLeft,
  ChevronRight,
  ImageOff,
  LoaderCircle,
} from "lucide-react";
import type { KeyboardEvent } from "react";

import { useT } from "../../i18n";
import {
  Button,
  cn,
  Dialog,
  DialogDescription,
  DialogTitle,
  ImageDialogContent,
} from "../../ui";

/** A way to another image, at the side of the opened one, readable over any. */
const BESIDE = `
  absolute inset-y-0 my-auto bg-monitor/60 text-monitor-foreground
  hover:bg-monitor/80 hover:text-monitor-foreground
  focus-visible:inset-ring-2 focus-visible:inset-ring-monitor-foreground
  focus-visible:outline-transparent
  active:bg-monitor active:text-monitor-foreground
`;

/** Stands for an image on its way, or one that could not be loaded. */
export function Missing({ failed }: { readonly failed: boolean }) {
  const t = useT();
  return failed ? (
    <>
      <ImageOff aria-hidden="true" className="size-5" />
      {t("chat.retry")}
    </>
  ) : (
    <LoaderCircle aria-hidden="true" className="size-5 sign-in-spinner" />
  );
}

/**
 * One image of a message, sent or still being written, over the dimmed page.
 * With more than one, the buttons at its sides and the arrow keys go through
 * them, from the last on to the first, and Home and End to either end. The
 * keys do so wherever the focus is in the dialog, also on Close.
 */
export function ImageViewer({
  open,
  onOpenChange,
  index,
  count,
  onIndexChange,
  url,
  onRetry,
  alone,
  description,
  onReturnFocus,
}: {
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  /** Which image shows, from 0. */
  readonly index: number;
  readonly count: number;
  readonly onIndexChange: (index: number) => void;
  /** Of the one that shows: undefined on its way, null when it failed. */
  readonly url: string | null | undefined;
  /** Loads the one that shows again; for images that can fail. */
  readonly onRetry?: () => void;
  /** The name of an image without others. */
  readonly alone: string;
  /** What the images are, as a sentence without its period. */
  readonly description: string;
  /** Once closed: focuses what stands for the image shown last. */
  readonly onReturnFocus: () => void;
}) {
  const t = useT();
  const several = count > 1;
  const name = several
    ? t("chat.images.nth", {
        number: String(index + 1),
        total: String(count),
      })
    : alone;

  const go = (next: number) => {
    onIndexChange((next + count) % count);
  };
  const goByKey = (event: KeyboardEvent) => {
    if (
      !several ||
      event.nativeEvent.isComposing ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey
    ) {
      return;
    }
    switch (event.key) {
      case "ArrowLeft":
        go(index - 1);
        break;
      case "ArrowRight":
        go(index + 1);
        break;
      case "Home":
        go(0);
        break;
      case "End":
        go(count - 1);
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <ImageDialogContent
        src={url ?? undefined}
        alt={name}
        // On the way down, before the focused button can take the key.
        onKeyDownCapture={goByKey}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          onReturnFocus();
        }}
        controls={
          <>
            {url === null ? (
              <Button
                variant="outline"
                aria-label={t("chat.images.retry", {
                  number: String(index + 1),
                })}
                onClick={onRetry}
              >
                <Missing failed />
              </Button>
            ) : null}
            {several ? (
              <>
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={t("chat.images.previous")}
                  onClick={() => {
                    go(index - 1);
                  }}
                  className={cn(
                    BESIDE,
                    `
                      left-4
                      pointer-coarse:left-2
                    `,
                  )}
                >
                  <ChevronLeft aria-hidden="true" className="size-5" />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={t("chat.images.next")}
                  onClick={() => {
                    go(index + 1);
                  }}
                  className={cn(
                    BESIDE,
                    `
                      right-4
                      pointer-coarse:right-2
                    `,
                  )}
                >
                  <ChevronRight aria-hidden="true" className="size-5" />
                </Button>
              </>
            ) : null}
          </>
        }
      >
        <DialogTitle aria-live="polite" className="sr-only">
          {name}
        </DialogTitle>
        <DialogDescription className="sr-only">
          {several ? t("chat.images.keys", { description }) : description}
        </DialogDescription>
        {url === undefined ? <Missing failed={false} /> : null}
      </ImageDialogContent>
    </Dialog>
  );
}
