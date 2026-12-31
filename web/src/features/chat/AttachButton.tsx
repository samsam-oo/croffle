import { Paperclip } from "lucide-react";
import { useRef } from "react";

import { t } from "../../i18n";
import { Button, cn, Input } from "../../ui";

/** Chooses what goes with the message in the field it stands beside. */
export function AttachButton({
  takesFiles,
  disabled,
  className,
  onFiles,
}: {
  /** Any file, not only images. */
  readonly takesFiles: boolean;
  readonly disabled: boolean;
  readonly className?: string;
  readonly onFiles: (files: readonly File[]) => void;
}) {
  const chooser = useRef<HTMLInputElement>(null);
  const label = t(
    takesFiles ? "composer.attach.files" : "composer.attach.images",
  );
  return (
    <>
      <Input
        ref={chooser}
        type="file"
        // Any text file may be code, whatever its name.
        accept={takesFiles ? undefined : "image/*"}
        multiple
        hidden
        onChange={(event) => {
          const input = event.currentTarget;
          onFiles(Array.from(input.files ?? []));
          // The same file can be chosen again once removed.
          input.value = "";
        }}
      />
      <Button
        size="icon"
        variant="ghost"
        aria-label={label}
        title={label}
        disabled={disabled}
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={() => {
          chooser.current?.click();
        }}
        className={cn(className)}
      >
        <Paperclip aria-hidden="true" className="size-4" />
      </Button>
    </>
  );
}
