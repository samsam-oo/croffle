import {
  Button,
  Dialog,
  DialogDescription,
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
  const name = `${title} screenshot`;
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button
          variant="ghost"
          aria-label={`Open ${name}`}
          className="max-w-full self-start p-1"
        >
          {/* A height of its own, so the log does not move as it loads. */}
          <img
            src={url}
            alt=""
            className="h-24 max-w-full rounded-md object-contain"
          />
        </Button>
      </DialogTrigger>
      <ImageDialogContent src={url} alt={name}>
        <DialogTitle className="sr-only">{name}</DialogTitle>
        <DialogDescription className="sr-only">
          The picture the AI got from this step
        </DialogDescription>
      </ImageDialogContent>
    </Dialog>
  );
}
