import { Maximize2 } from "lucide-react";

import {
  Button,
  Dialog,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
  ImageDialogContent,
} from "../../../ui";

/** A button in the corner of a picture that opens it over the dimmed page. */
export function Enlarge({
  url,
  name,
}: {
  /** A `data:` URL; the app's policy allows no `blob:` picture. */
  readonly url: string;
  readonly name: string;
}) {
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button
          variant="secondary"
          size="icon"
          aria-label={`Open ${name} larger`}
          title="Open larger"
          className="absolute top-2 right-2"
        >
          <Maximize2 aria-hidden="true" className="size-4" />
        </Button>
      </DialogTrigger>
      <ImageDialogContent src={url} alt={name}>
        <DialogTitle className="sr-only">{name}</DialogTitle>
        <DialogDescription className="sr-only">
          The picture this question is about, larger
        </DialogDescription>
      </ImageDialogContent>
    </Dialog>
  );
}

/** The bot's latest screenshot, which the options beside it refer to. */
export function ScreenPicture({
  screenshot,
}: {
  readonly screenshot: string | undefined;
}) {
  if (screenshot === undefined) {
    return (
      <p
        className="
          self-start rounded-lg bg-surface-sunken px-3 py-2 text-sm
          text-muted-foreground
        "
      >
        No recent screenshot on this device. Open Screen to see what the bot
        sees.
      </p>
    );
  }
  return (
    <figure className="flex min-w-0 flex-col gap-1">
      <div className="relative">
        <img
          src={screenshot}
          alt="Latest screenshot from the bot"
          className="w-full rounded-lg bg-surface-sunken object-contain"
        />
        <Enlarge url={screenshot} name="Latest screenshot" />
      </div>
      <figcaption className="text-xs text-muted-foreground">
        Latest screenshot. The screen may have changed since.
      </figcaption>
    </figure>
  );
}
