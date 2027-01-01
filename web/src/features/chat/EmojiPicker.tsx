import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentType,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

import { t, useLocale } from "../../i18n";
import {
  BottomSheetContent,
  Button,
  composes,
  Dialog,
  DialogTitle,
  place,
  usePhoneLayout,
  type Anchor,
} from "../../ui";
import type { EmojiPanelProps } from "./EmojiPanel";

/** Draws the emoji; comes with their data once the first picker opens. */
let Panel: ComponentType<EmojiPanelProps> | null = null;

/** Room between the picker and what it opens from, in px. */
const GAP = 8;

/** Where not every emoji can be given: those that can, and why. */
export interface EmojiLimit {
  readonly only: readonly string[];
  readonly why: string;
}

interface Choosing {
  /** What the user has given already, which a press takes back. */
  readonly own: ReadonlySet<string>;
  readonly limit?: EmojiLimit | undefined;
  readonly onPick: (emoji: string) => void;
}

/** The panel, and until it is there nothing, or why it did not come. */
function Content({
  columns,
  search,
  choosing: { own, limit, onPick },
  onShown,
}: {
  readonly columns: 8 | 9;
  readonly search: RefObject<HTMLInputElement | null>;
  readonly choosing: Choosing;
  /** Called once the panel is there. */
  readonly onShown?: () => void;
}) {
  const [Shown, setShown] = useState(() => Panel);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (Shown !== null || failed) return;
    let gone = false;
    import("./EmojiPanel").then(
      ({ EmojiPanel }) => {
        Panel = EmojiPanel;
        if (!gone) setShown(() => EmojiPanel);
      },
      () => {
        if (!gone) setFailed(true);
      },
    );
    return () => {
      gone = true;
    };
  }, [Shown, failed]);
  const there = Shown !== null;
  const shown = useEffectEvent(() => onShown?.());
  useLayoutEffect(() => {
    if (there) shown();
  }, [there]);
  if (Shown !== null) {
    return (
      <Shown
        columns={columns}
        own={own}
        only={limit?.only}
        note={limit?.why}
        search={search}
        onPick={onPick}
      />
    );
  }
  return failed ? (
    <div
      className="
        flex flex-1 flex-col items-center justify-center gap-3 px-4 text-center
      "
    >
      <p role="alert" className="text-sm text-muted-foreground">
        {t("chat.emoji.failed")}
      </p>
      <Button
        variant="secondary"
        size="sm"
        onClick={() => {
          setFailed(false);
        }}
      >
        {t("common.tryAgain")}
      </Button>
    </div>
  ) : (
    <p role="status" className="sr-only">
      {t("common.loading")}
    </p>
  );
}

/** Over the page at `anchor`, without taking the page away. */
function Popover({
  anchor,
  onClose,
  children,
}: {
  readonly anchor: Anchor;
  /** `back` where the focus is still in it. */
  readonly onClose: (back: boolean) => void;
  readonly children: ReactNode;
}) {
  const popup = useRef<HTMLDivElement>(null);
  const close = useEffectEvent(onClose);
  useLayoutEffect(() => {
    const element = popup.current;
    if (element === null) return;
    if ("showPopover" in element) {
      element.popover = "manual";
      element.showPopover();
    }
    const fit = () => {
      place(element, anchor, { gap: GAP });
    };
    fit();
    element.focus({ preventScroll: true });
    const listening = new AbortController();
    const { signal } = listening;
    const capture = { capture: true, signal };
    window.addEventListener("resize", fit, { signal });
    window.visualViewport?.addEventListener("resize", fit, { signal });
    document.addEventListener(
      "pointerdown",
      ({ target }) => {
        if (target instanceof Node && !element.contains(target)) {
          close(false);
        }
      },
      capture,
    );
    // On the window, ahead of what Escape does in the chat.
    window.addEventListener(
      "keydown",
      (event) => {
        if (event.key !== "Escape" || composes(event)) return;
        event.preventDefault();
        event.stopPropagation();
        close(true);
      },
      capture,
    );
    return () => {
      listening.abort();
    };
  }, [anchor]);
  return createPortal(
    <div
      ref={popup}
      role="dialog"
      aria-label={t("chat.emoji.title")}
      tabIndex={-1}
      data-slot="emoji-picker"
      className="
        fixed z-modal flex emoji-popover animate-pop-in flex-col overflow-hidden
        rounded-2xl bg-surface-raised text-foreground shadow-md emoji-panel
        focus:outline-none
      "
      onBlur={({ relatedTarget, currentTarget }) => {
        if (
          relatedTarget instanceof Node &&
          !currentTarget.contains(relatedTarget)
        ) {
          onClose(false);
        }
      }}
    >
      {children}
    </div>,
    document.body,
  );
}

/**
 * All the emoji to choose one from: at `anchor` on a wide screen, in a sheet
 * from the bottom on any other. `onClose` closes it, whichever way.
 */
export function EmojiPicker({
  anchor,
  opener,
  onClose,
  ...choosing
}: Choosing & {
  readonly anchor: Anchor;
  /** Gets the focus back. */
  readonly opener: Element | null;
  readonly onClose: () => void;
}) {
  useLocale();
  const phone = usePhoneLayout();
  const search = useRef<HTMLInputElement>(null);
  const restore = () => {
    if (opener instanceof HTMLElement) opener.focus({ preventScroll: true });
  };
  if (phone) {
    return (
      <Dialog
        open
        onOpenChange={(open) => {
          if (!open) onClose();
        }}
      >
        <BottomSheetContent
          aria-describedby={undefined}
          className="
            emoji-sheet safe-bottom emoji-panel
            focus:outline-none
          "
          onOpenAutoFocus={(event) => {
            // The list first: the field would bring the keyboard over it.
            event.preventDefault();
            if (event.currentTarget instanceof HTMLElement) {
              event.currentTarget.focus({ preventScroll: true });
            }
          }}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            restore();
          }}
        >
          <DialogTitle className="sr-only">{t("chat.emoji.title")}</DialogTitle>
          <Content columns={8} search={search} choosing={choosing} />
        </BottomSheetContent>
      </Dialog>
    );
  }
  return (
    <Popover
      anchor={anchor}
      onClose={(back) => {
        if (back) restore();
        onClose();
      }}
    >
      <Content
        columns={9}
        search={search}
        choosing={{
          ...choosing,
          onPick: (emoji) => {
            restore();
            choosing.onPick(emoji);
          },
        }}
        onShown={() => {
          if (window.matchMedia("(pointer: fine)").matches) {
            search.current?.focus({ preventScroll: true });
          }
        }}
      />
    </Popover>
  );
}
