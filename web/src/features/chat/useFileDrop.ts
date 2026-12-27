import { useEffect, useState, type DragEvent } from "react";

export interface FileDropProps {
  readonly onDragOver: (event: DragEvent<HTMLElement>) => void;
  readonly onDragLeave: (event: DragEvent<HTMLElement>) => void;
  readonly onDrop: (event: DragEvent<HTMLElement>) => void;
}

function hasFiles(transfer: DataTransfer | null): boolean {
  return transfer?.types.includes("Files") === true;
}

/**
 * Lets files be dropped on the element that gets `bind` while `enabled`, and
 * tells whether some are held over it. Dragged text and rows stay as they
 * are.
 */
export function useFileDrop(
  enabled: boolean,
  onFiles: (files: readonly File[]) => void,
): { readonly over: boolean; readonly bind: FileDropProps } {
  return useTransferDrop(enabled, (event) => {
    onFiles(Array.from(event.dataTransfer.files));
  });
}

/** Directory drops need access to the transfer during the drop event. */
export function useTransferDrop(
  enabled: boolean,
  onDrop: FileDropProps["onDrop"],
): { readonly over: boolean; readonly bind: FileDropProps } {
  const [over, setOver] = useState(false);

  useEffect(() => {
    // Closing an import dialog must not unregister the composer's guard.
    function refuse(event: globalThis.DragEvent) {
      if (event.defaultPrevented || !hasFiles(event.dataTransfer)) return;
      event.preventDefault();
      if (event.dataTransfer !== null) event.dataTransfer.dropEffect = "none";
    }
    window.addEventListener("dragover", refuse);
    window.addEventListener("drop", refuse);
    return () => {
      window.removeEventListener("dragover", refuse);
      window.removeEventListener("drop", refuse);
    };
  }, []);

  return {
    over: over && enabled,
    bind: {
      onDragOver(event) {
        if (enabled && hasFiles(event.dataTransfer)) {
          event.preventDefault();
          event.dataTransfer.dropEffect = "copy";
          setOver(true);
        }
      },
      onDragLeave(event) {
        const next = event.relatedTarget;
        if (!(next instanceof Node && event.currentTarget.contains(next))) {
          setOver(false);
        }
      },
      onDrop(event) {
        setOver(false);
        if (enabled && hasFiles(event.dataTransfer)) {
          event.preventDefault();
          onDrop(event);
        }
      },
    },
  };
}
