import { X } from "lucide-react";
import { useRef, useState } from "react";

import { t } from "../../i18n";
import { Button, cn } from "../../ui";
import type { AttachedFile, Attachment } from "./attachments";
import { ImageViewer } from "./ImageViewer";
import { FileLabel } from "./MessageFiles";
import { fileSize } from "./text";
import { Thumbnail } from "./Thumbnail";

/** `keyboard`: by a key, so the focus was on the button that goes. */
type OnRemove = (id: number, keyboard: boolean) => void;

function RemoveButton({
  id,
  label,
  disabled,
  onRemove,
}: {
  readonly id: number;
  readonly label: string;
  readonly disabled: boolean;
  readonly onRemove: OnRemove;
}) {
  return (
    <Button
      size="icon"
      variant="ghost"
      aria-label={label}
      disabled={disabled}
      onMouseDown={(event) => {
        // Keep focus, and the on-screen keyboard, where it was.
        event.preventDefault();
      }}
      onClick={(event) => {
        onRemove(id, event.detail === 0);
      }}
      // As far from the end as from the top and bottom, which touch fills.
      className="
        mr-2
        pointer-coarse:mr-0
      "
    >
      <X aria-hidden="true" className="size-4" />
    </Button>
  );
}

/**
 * The images and files that go with the message being written, in the order
 * they are sent, in one row that scrolls. Each image opens over the dimmed
 * page, with the way to the others. While `sending` they stay, dimmed.
 */
export function AttachmentStrip({
  images,
  files,
  sending,
  onRemove,
  className,
}: {
  readonly images: readonly Attachment[];
  readonly files: readonly AttachedFile[];
  readonly sending: boolean;
  readonly onRemove: OnRemove;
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
        aria-label={t("composer.attach.list")}
        aria-busy={sending}
        className={cn("flex gap-2 overflow-x-auto p-1", className)}
      >
        {images.map(({ id, image, url }, index) => (
          <li
            key={id}
            className="
              flex shrink-0 items-center gap-2 rounded-lg bg-surface-raised
              pointer-coarse:gap-0
            "
          >
            <Button
              ref={(element) => {
                previews.current[index] = element;
              }}
              variant="ghost"
              aria-haspopup="dialog"
              aria-label={t("composer.attach.preview", {
                number: String(index + 1),
              })}
              disabled={sending}
              onClick={() => {
                setShown(id);
                setOpen(true);
              }}
              className="relative overflow-hidden rounded-lg p-0"
            >
              <Thumbnail
                image={{ image, url }}
                className="h-12 w-12 rounded-lg object-cover"
              >
                <span className="h-12 w-12" />
              </Thumbnail>
            </Button>
            <RemoveButton
              id={id}
              label={t("composer.attach.removeImage", {
                number: String(index + 1),
              })}
              disabled={sending}
              onRemove={onRemove}
            />
          </li>
        ))}
        {files.map(({ id, name, data, reading }) => (
          <li
            key={id}
            title={name}
            className={cn(
              `
                flex min-h-12 max-w-2/3 shrink-0 items-center gap-2 rounded-lg
                bg-surface-raised pl-3
              `,
              sending && "opacity-50",
            )}
          >
            <FileLabel
              name={name}
              note={
                reading ? t("composer.attach.readingFile") : fileSize(data.size)
              }
              busy={reading}
            />
            <RemoveButton
              id={id}
              label={t("composer.attach.remove", { name })}
              disabled={sending}
              onRemove={onRemove}
            />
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
        alone={t("composer.attach.image", { number: "1" })}
        description={t(
          images.length === 1
            ? "composer.attach.toSend"
            : "composer.attach.toSendMany",
        )}
        onReturnFocus={() => {
          previews.current[shownIndex]?.focus();
        }}
      />
    </>
  );
}
