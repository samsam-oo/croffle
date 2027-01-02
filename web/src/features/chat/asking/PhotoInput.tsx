import { Check, CircleAlert, ImagePlus, LoaderCircle, X } from "lucide-react";
import { useRef, useState } from "react";

import { useT } from "../../../i18n";
import { Button, cn, Input } from "../../../ui";
import { ImageViewer } from "../ImageViewer";
import { Thumbnail } from "../Thumbnail";
import { useFileDrop } from "../useFileDrop";
import { photosOf, type PhotoLine, type PhotoState } from "./photos";
import type { Answer, Question } from "./types";

const STATES = {
  done: { icon: Check, text: "chatAsking.photo.done" },
  sending: { icon: LoaderCircle, text: "chatAsking.photo.sending" },
  waiting: { icon: null, text: "chatAsking.photo.waiting" },
  failed: { icon: CircleAlert, text: "chatAsking.photo.failed" },
} as const;

/** Over a photo, how far it is on its way to the engine. */
function StateCover({ state }: { readonly state: PhotoState }) {
  const t = useT();
  const { icon: Icon, text } = STATES[state];
  return (
    <span
      className="
        pointer-events-none absolute inset-0 flex flex-col items-center
        justify-center gap-0.5 rounded-lg bg-monitor/60 text-xs font-medium
        text-monitor-foreground
      "
    >
      {Icon === null ? null : (
        <Icon
          aria-hidden="true"
          className={cn("size-4", state === "sending" && "sign-in-spinner")}
        />
      )}
      {t(text)}
    </span>
  );
}

/**
 * Photos chosen, taken, dropped or pasted here, as small tiles with a way to
 * see each one whole and to take it out. Three and the button fit in one row
 * of a phone; neither sending them nor a failure changes the height. The line
 * below says what fits, or what is wrong.
 */
export function PhotoInput({
  question,
  answer,
  field,
}: {
  readonly question: Question;
  readonly answer: Answer | undefined;
  readonly field: PhotoLine;
}) {
  const t = useT();
  const { reading, states, room, lineId, missing, onAdd, onRemove } = field;
  const photos = photosOf(answer);
  const chooser = useRef<HTMLInputElement>(null);
  const add = useRef<HTMLButtonElement>(null);
  const tiles = useRef(new Map<number, HTMLButtonElement>());
  const [open, setOpen] = useState(false);
  const [shown, setShown] = useState<number | null>(null);
  const shownIndex = photos.findIndex(({ id }) => id === shown);
  if (open && shownIndex === -1) setOpen(false);
  const drop = useFileDrop(true, onAdd);
  const wrong = field.problem === null ? missing : t(field.problem);

  return (
    <div className="flex min-w-0 flex-col gap-2">
      <div
        {...drop.bind}
        className={cn(
          "relative rounded-lg bg-input p-3",
          drop.over && "outline-2 outline-offset-2 outline-field-ring",
        )}
      >
        <ul
          aria-label={question.title}
          className={cn("flex flex-wrap gap-2", drop.over && "opacity-20")}
        >
          {photos.map((photo, index) => {
            const number = String(index + 1);
            const state = states.get(photo.id);
            return (
              <li key={photo.id} className="relative h-16 w-16">
                <Button
                  ref={(element) => {
                    if (element === null) tiles.current.delete(photo.id);
                    else tiles.current.set(photo.id, element);
                  }}
                  variant="ghost"
                  aria-haspopup="dialog"
                  aria-label={t("chatAsking.photo.open", { number })}
                  className={cn(
                    "relative overflow-hidden rounded-lg p-0",
                    state !== undefined && "disabled:opacity-100",
                  )}
                  onClick={() => {
                    setShown(photo.id);
                    setOpen(true);
                  }}
                >
                  <Thumbnail image={photo} className="h-16 w-16 object-cover">
                    <span className="flex h-16 w-16 items-center justify-center">
                      <LoaderCircle
                        aria-hidden="true"
                        className="size-4 sign-in-spinner"
                      />
                    </span>
                  </Thumbnail>
                </Button>
                {state === undefined ? null : <StateCover state={state} />}
                {state === "failed" ? (
                  <span
                    aria-hidden="true"
                    className="
                      pointer-events-none absolute inset-0 rounded-lg
                      inset-ring-2 inset-ring-destructive
                    "
                  />
                ) : null}
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={t("chatAsking.photo.remove", { number })}
                  // Partly beside the tile, as the rest of it opens the photo.
                  className="
                    absolute -top-1 -right-1
                    disabled:hidden
                    pointer-coarse:-top-3 pointer-coarse:-right-3
                  "
                  onClick={() => {
                    onRemove(photo.id);
                    const next = photos[index + 1] ?? photos[index - 1];
                    const other =
                      next === undefined
                        ? undefined
                        : tiles.current.get(next.id);
                    (other ?? add.current)?.focus();
                  }}
                >
                  <span
                    className="
                      flex h-5 w-5 items-center justify-center rounded-full
                      bg-monitor/60 text-monitor-foreground
                    "
                  >
                    <X aria-hidden="true" className="size-4" />
                  </span>
                </Button>
              </li>
            );
          })}
          {room ? (
            <li>
              <Button
                ref={add}
                variant="ghost"
                aria-busy={reading}
                aria-describedby={lineId}
                className="rounded-lg bg-surface-raised p-0 text-xs font-normal"
                onClick={() => {
                  chooser.current?.click();
                }}
              >
                <span
                  className="
                    flex h-16 w-16 flex-col items-center justify-center gap-1
                    rounded-lg border border-border
                  "
                >
                  {reading ? (
                    <LoaderCircle
                      aria-hidden="true"
                      className="size-5 sign-in-spinner"
                    />
                  ) : (
                    <ImagePlus aria-hidden="true" className="size-5" />
                  )}
                  {t("chatAsking.photo.add")}
                </span>
              </Button>
            </li>
          ) : null}
        </ul>
        {drop.over ? (
          <p
            className="
              pointer-events-none absolute inset-0 flex items-center
              justify-center text-sm font-medium text-foreground
            "
          >
            {t("composer.attach.drop")}
          </p>
        ) : null}
        <Input
          ref={chooser}
          type="file"
          // A phone offers its camera for it too.
          accept="image/*"
          multiple
          hidden
          aria-label={question.title}
          onChange={(event) => {
            const input = event.currentTarget;
            onAdd(Array.from(input.files ?? []));
            // The same file can be chosen again once removed.
            input.value = "";
          }}
        />
      </div>
      <p
        id={lineId}
        role={wrong === null ? undefined : "alert"}
        className={cn(
          "text-xs",
          wrong === null ? "text-muted-foreground" : "text-destructive",
        )}
      >
        {wrong ?? (
          <>
            {t("chatAsking.photo.limits")}
            <span className="pointer-coarse:hidden">
              {" "}
              {t("chatAsking.photo.ways")}
            </span>
          </>
        )}
      </p>
      <ImageViewer
        open={open}
        onOpenChange={setOpen}
        index={shownIndex}
        count={photos.length}
        onIndexChange={(index) => {
          setShown(photos[index]?.id ?? null);
        }}
        url={photos[shownIndex]?.url}
        alone={t("chat.images.only")}
        description={question.title}
        onReturnFocus={() => {
          tiles.current.get(shown ?? 0)?.focus();
        }}
      />
    </div>
  );
}
