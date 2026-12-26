import { X } from "lucide-react";
import { useRef, useState } from "react";

import { Button, cn } from "../../ui";
import type { Attachment } from "./attachments";
import { ImageViewer } from "./ImageViewer";

/**
 * The images that go with the message being written, in the order they are
 * sent, in one row that scrolls. Each opens over the dimmed page, with the way
 * to the others. While `sending` they stay, dimmed.
 */
export function AttachmentStrip({
  images,
  sending,
  onRemove,
  className,
}: {
  readonly images: readonly Attachment[];
  readonly sending: boolean;
  /** `keyboard`: by a key, so the focus was on the button that goes. */
  readonly onRemove: (id: number, keyboard: boolean) => void;
  readonly className?: string;
}) {
  const previews = useRef<(HTMLButtonElement | null)[]>([]);
  const [open, setOpen] = useState(false);
  // By its ID: others may still be added while it shows.
  const [shown, setShown] = useState<number | null>(null);
  const shownIndex = images.findIndex(({ id }) => id === shown);
  // Gone with its draft, it must not open again when that comes back.
  if (open && shownIndex === -1) {
    setOpen(false);
  }

  return (
    <>
      <ul
        aria-label="Images to send"
        aria-busy={sending}
        className={cn("flex gap-2 overflow-x-auto p-1", className)}
      >
        {images.map(({ id, url }, index) => (
          <li
            key={id}
            className="flex shrink-0 items-center rounded-lg bg-surface-raised"
          >
            <Button
              ref={(element) => {
                previews.current[index] = element;
              }}
              variant="ghost"
              aria-haspopup="dialog"
              aria-label={`Preview image ${(index + 1).toString()}`}
              disabled={sending}
              onClick={() => {
                setShown(id);
                setOpen(true);
              }}
              className="overflow-hidden rounded-lg p-0"
            >
              <img
                src={url}
                alt=""
                className="h-12 w-12 rounded-lg object-cover"
              />
            </Button>
            <Button
              size="icon"
              variant="ghost"
              aria-label={`Remove image ${(index + 1).toString()}`}
              disabled={sending}
              onMouseDown={(event) => {
                // Keep focus, and the on-screen keyboard, where it was.
                event.preventDefault();
              }}
              onClick={(event) => {
                onRemove(id, event.detail === 0);
              }}
            >
              <X aria-hidden="true" className="size-4" />
            </Button>
          </li>
        ))}
      </ul>
      <ImageViewer
        open={open}
        onOpenChange={setOpen}
        index={shownIndex}
        count={images.length}
        onIndexChange={(index) => {
          setShown(images[index]?.id ?? null);
        }}
        url={images[shownIndex]?.url}
        alone="Image 1"
        description={
          images.length === 1
            ? "The image to send with this message"
            : "The images to send with this message"
        }
        onReturnFocus={() => {
          previews.current[shownIndex]?.focus();
        }}
      />
    </>
  );
}
