import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../ui";
import type { Shot } from "../screen/shots";

/** To the second, since a bot takes several steps a minute. */
const clock = new Intl.DateTimeFormat(undefined, { timeStyle: "medium" });

/** One screenshot, which opens larger. */
function ShotButton({ shot: { title, time, url } }: { readonly shot: Shot }) {
  const taken = clock.format(time);
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button
          variant="ghost"
          aria-label={`Open screenshot of ${title}, ${taken}`}
          className="p-1"
        >
          <img src={url} alt="" className="h-24 rounded-md" />
        </Button>
      </DialogTrigger>
      <DialogContent
        className="
          sm:w-11/12
          md:w-11/12
          lg:w-4/5
          xl:w-3/4
        "
      >
        <DialogHeader>
          <DialogTitle>Step screenshot</DialogTitle>
          <DialogDescription>
            {title}, {taken}
          </DialogDescription>
        </DialogHeader>
        <img
          src={url}
          alt={`Screen of ${title} after a step`}
          className="self-center rounded-lg"
        />
      </DialogContent>
    </Dialog>
  );
}

/**
 * What the live view showed at the ends of a bot's steps, oldest first, in
 * the bot's lane below the step they follow. The newest strip of the chat
 * says how long they stay and turns them off, which removes them all.
 */
export function ShotStrip({
  shots,
  onTurnOff,
}: {
  readonly shots: readonly Shot[];
  /** Null in every strip but the newest. */
  readonly onTurnOff: (() => void) | null;
}) {
  return (
    <li data-slot="step-shots" className="mt-2 flex gap-3">
      <span aria-hidden="true" className="w-8 shrink-0" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <ul
          aria-label="Step screenshots"
          className="flex gap-1 overflow-x-auto p-1"
        >
          {shots.map((shot) => (
            <li key={shot.cursor.toString()} className="flex shrink-0">
              <ShotButton shot={shot} />
            </li>
          ))}
        </ul>
        {onTurnOff === null ? null : (
          <div className="flex flex-wrap items-center gap-x-2 px-2">
            <p className="text-xs text-muted-foreground">
              Only on this page until you leave the chat.
            </p>
            <Button variant="ghost" size="sm" onClick={onTurnOff}>
              Turn off
            </Button>
          </div>
        )}
      </div>
    </li>
  );
}
