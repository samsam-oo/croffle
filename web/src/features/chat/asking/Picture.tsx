import { Maximize2 } from "lucide-react";

import { useT } from "../../../i18n";
import {
  Button,
  Dialog,
  DialogTitle,
  DialogTrigger,
  ImageDialogContent,
} from "../../../ui";

/** A button in the corner of a picture that opens it over the dimmed page. */
export function Enlarge({
  url,
  name,
  label,
}: {
  /** A `data:` URL; the app's policy allows no `blob:` picture. */
  readonly url: string;
  readonly name: string;
  /** What the button does, with the name of the picture. */
  readonly label: string;
}) {
  const t = useT();
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button
          variant="secondary"
          size="icon"
          aria-label={label}
          title={t("chatAsking.picture.open")}
          className="absolute top-2 right-2"
        >
          <Maximize2 aria-hidden="true" className="size-4" />
        </Button>
      </DialogTrigger>
      <ImageDialogContent src={url} alt={name} aria-describedby={undefined}>
        <DialogTitle className="sr-only">{name}</DialogTitle>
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
  const t = useT();
  if (screenshot === undefined) {
    return (
      <p
        className="
          self-start rounded-lg bg-surface-sunken px-3 py-2 text-sm
          text-muted-foreground
        "
      >
        {t("chatAsking.picture.noScreenshot")}
      </p>
    );
  }
  return (
    <figure className="flex min-w-0 flex-col gap-1">
      <div className="relative">
        <img
          src={screenshot}
          alt={t("chatAsking.picture.screenshotAlt")}
          className="w-full rounded-lg bg-surface-sunken object-contain"
        />
        <Enlarge
          url={screenshot}
          name={t("chatAsking.picture.screenshot")}
          label={t("chatAsking.picture.openScreenshot")}
        />
      </div>
      <figcaption className="text-xs text-muted-foreground">
        {t("chatAsking.picture.screenshot")}
      </figcaption>
    </figure>
  );
}
