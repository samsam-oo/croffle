import { ImageOff, LoaderCircle, Maximize2 } from "lucide-react";
import { useRef, useState } from "react";

import { useT } from "../../../i18n";
import { Button, buttonVariants, cn } from "../../../ui";
import { usePictures } from "../images";
import { ImageViewer } from "../ImageViewer";
import { Thumbnail } from "../Thumbnail";
import { useNear } from "../useNear";
import { questionPlaces } from "./pictures";
import type { Question } from "./types";

/**
 * The pictures a question is about, whole and at one height, whether they are
 * there yet or not: one alone as wide as the card, more in a row that scrolls
 * and lets the next one be seen. A press anywhere on one opens it.
 */
export function QuestionPictures({
  question,
  deviceKey,
}: {
  readonly question: Question;
  readonly deviceKey: string;
}) {
  const t = useT();
  const places = questionPlaces(question);
  const count = places.length;
  const row = useRef<HTMLUListElement>(null);
  const tiles = useRef<(HTMLButtonElement | null)[]>([]);
  const near = useNear(row);
  const [first, setFirst] = useState(0);
  const [open, setOpen] = useState(false);
  const [shown, setShown] = useState(0);
  const { images, retry } = usePictures(
    { key: deviceKey },
    places,
    near === true || open,
  );
  const url = images.get(places[shown] ?? "");
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <ul
        ref={row}
        aria-label={t("chatAsking.picture.list", { question: question.title })}
        className={cn(
          "flex min-w-0 gap-2 rounded-lg",
          count > 1 && "snap-x snap-mandatory pictures-row overflow-x-auto",
        )}
        onScroll={({ currentTarget: list }) => {
          const { scrollLeft, clientWidth, scrollWidth } = list;
          const width = list.firstElementChild?.clientWidth ?? clientWidth;
          // The last one cannot come as far to the left as the others.
          const last = scrollLeft + clientWidth >= scrollWidth - 1;
          setFirst(last ? count - 1 : Math.round(scrollLeft / width));
        }}
      >
        {places.map((place, index) => {
          const image = images.get(place);
          const number = String(index + 1);
          const waiting = (
            <span
              className="
                flex picture-large w-full flex-col items-center justify-center
                gap-2 text-sm text-muted-foreground
              "
            >
              {image === null ? (
                <>
                  <ImageOff aria-hidden="true" className="size-5" />
                  {t("chatAsking.picture.failed")}
                  <Button
                    variant="secondary"
                    size="sm"
                    aria-label={t("chat.images.retry", { number })}
                    onClick={() => {
                      retry(place);
                    }}
                  >
                    {t("chatAsking.retry")}
                  </Button>
                </>
              ) : (
                <>
                  <LoaderCircle
                    aria-hidden="true"
                    className="size-5 sign-in-spinner"
                  />
                  {t("chatAsking.picture.loading")}
                </>
              )}
            </span>
          );
          return (
            <li
              // The same picture may be named twice.
              key={index}
              className={cn(
                `
                  relative picture-large shrink-0 snap-start overflow-hidden
                  rounded-lg bg-surface-sunken
                `,
                count === 1 ? "w-full" : "w-4/5",
              )}
            >
              {image === null || image === undefined ? (
                waiting
              ) : (
                <Button
                  ref={(element) => {
                    tiles.current[index] = element;
                  }}
                  variant="ghost"
                  aria-haspopup="dialog"
                  aria-label={t("chat.images.open", { number })}
                  className="relative w-full overflow-hidden p-0"
                  onClick={() => {
                    setShown(index);
                    setOpen(true);
                  }}
                >
                  <Thumbnail
                    image={image}
                    className="picture-large w-full object-contain"
                  >
                    {waiting}
                  </Thumbnail>
                  <span
                    aria-hidden="true"
                    className={cn(
                      buttonVariants({ variant: "secondary", size: "icon" }),
                      "absolute top-2 right-2",
                    )}
                  >
                    <Maximize2 className="size-4" />
                  </span>
                </Button>
              )}
            </li>
          );
        })}
      </ul>
      {count > 1 ? (
        <p
          aria-hidden="true"
          className="text-right text-xs text-muted-foreground tabular-nums"
        >
          {first + 1}/{count}
        </p>
      ) : null}
      <ImageViewer
        open={open}
        onOpenChange={setOpen}
        index={shown}
        count={count}
        onIndexChange={setShown}
        url={url === null ? null : url?.url}
        onRetry={() => {
          retry(places[shown] ?? "");
        }}
        alone={t("chat.images.only")}
        description={t("chatAsking.picture.list", { question: question.title })}
        onReturnFocus={() => {
          tiles.current[shown]?.focus();
        }}
      />
    </div>
  );
}
