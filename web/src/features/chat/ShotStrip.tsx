import { t } from "../../i18n";
import {
  Button,
  Dialog,
  DialogTitle,
  DialogTrigger,
  ImageDialogContent,
} from "../../ui";
import type { Shot } from "../screen/shots";

/**
 * The screenshot the AI got from the step it stands in, which opens larger
 * over the dimmed page.
 */
export function ShotStrip({ shot: { title, url } }: { readonly shot: Shot }) {
  const name = t("chatTools.shot", { title });
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button
          variant="ghost"
          aria-label={t("chatTools.shot.open", { title })}
          className="max-w-full self-start p-1"
        >
          {/* A height of its own, so the log does not move as it loads. */}
          <img
            src={url}
            alt=""
            data-picture=""
            className="h-24 max-w-full rounded-md object-contain"
          />
        </Button>
      </DialogTrigger>
      <ImageDialogContent src={url} alt={name} aria-describedby={undefined}>
        <DialogTitle className="sr-only">{name}</DialogTitle>
      </ImageDialogContent>
    </Dialog>
  );
}
