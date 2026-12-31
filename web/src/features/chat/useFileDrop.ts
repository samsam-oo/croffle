import {
  useEffect,
  useRef,
  useState,
  type DragEvent,
  type RefObject,
} from "react";

import { modalOpen } from "../../ui";
import type { ComposerHandle } from "./Composer";

export interface FileDropProps {
  readonly onDragOver: (event: DragEvent<HTMLElement>) => void;
  readonly onDragLeave: (event: DragEvent<HTMLElement>) => void;
  readonly onDrop: (event: DragEvent<HTMLElement>) => void;
}

/**
 * How long files may seem gone before they are: a browser that does not tell
 * what they moved on to may only have moved within the element, and holding
 * them there tells so again at once.
 */
const GONE_MS = 150;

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

/**
 * Lets files be dropped anywhere on a chat's pane, which gets `bind`, for the
 * message being written there. A place within it that takes files itself, such
 * as a question's file field, and a dialog keep their own.
 */
export function useChatDrop(
  composer: RefObject<Pick<ComposerHandle, "canAttach" | "attach"> | null>,
): {
  readonly over: boolean;
  readonly bind: FileDropProps;
} {
  return useTransferDrop(
    (event) =>
      !event.defaultPrevented &&
      // React also passes on what happens in a dialog opened from the pane.
      event.target instanceof Node &&
      event.currentTarget.contains(event.target) &&
      !modalOpen() &&
      composer.current?.canAttach() === true,
    (event) => {
      composer.current?.attach(Array.from(event.dataTransfer.files));
    },
  );
}

/** Directory drops need access to the transfer during the drop event. */
export function useTransferDrop(
  enabled: boolean | ((event: DragEvent<HTMLElement>) => boolean),
  onDrop: FileDropProps["onDrop"],
): { readonly over: boolean; readonly bind: FileDropProps } {
  const [over, setOver] = useState(false);
  const leaving = useRef<number>(undefined);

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
      window.clearTimeout(leaving.current);
    };
  }, []);

  const takes = (event: DragEvent<HTMLElement>) =>
    hasFiles(event.dataTransfer) &&
    (typeof enabled === "boolean" ? enabled : enabled(event));
  return {
    over: over && enabled !== false,
    bind: {
      onDragOver(event) {
        window.clearTimeout(leaving.current);
        const taken = takes(event);
        if (taken) {
          event.preventDefault();
          event.dataTransfer.dropEffect = "copy";
        }
        setOver(taken);
      },
      onDragLeave(event) {
        const next = event.relatedTarget;
        if (next === null) {
          window.clearTimeout(leaving.current);
          leaving.current = window.setTimeout(() => {
            setOver(false);
          }, GONE_MS);
        } else if (!(
          next instanceof Node && event.currentTarget.contains(next)
        )) {
          setOver(false);
        }
      },
      onDrop(event) {
        window.clearTimeout(leaving.current);
        setOver(false);
        if (takes(event)) {
          event.preventDefault();
          onDrop(event);
        }
      },
    },
  };
}
