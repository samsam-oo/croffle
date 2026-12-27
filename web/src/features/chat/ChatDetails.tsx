import { ChevronLeft } from "lucide-react";
import {
  type ReactNode,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";

import { Button, cn, composes, modalOpen, useEdgeBack } from "../../ui";
import { useChatDetailsHistory, usePageRevealed } from "../shell/navigation";
import { useWide } from "../shell/useWide";
import { PlainText } from "./PlainText";

export function useChatDetails() {
  const { open, history } = useChatDetailsHistory();
  return { open, show: history.show, close: history.close };
}

/** A page over the still-mounted conversation, not a dialog over the workspace. */
export function ChatDetails({
  title,
  children,
  onBack,
  returnFocus,
}: {
  readonly title: string;
  readonly children: ReactNode;
  readonly onBack: () => void;
  readonly returnFocus: RefObject<HTMLButtonElement | null>;
}) {
  const page = useRef<HTMLElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const wide = useWide();
  const revealed = usePageRevealed();
  const [entrance] = useState(
    revealed
      ? null
      : wide
        ? "motion-safe:animate-fade-in"
        : "motion-safe:animate-pane-in",
  );
  const [leaving, setLeaving] = useState(false);
  useEdgeBack(page, !wide && !leaving, () => {
    // Don't snap back into view while waiting for the browser to go back.
    flushSync(() => {
      setLeaving(true);
    });
    onBack();
  });

  useLayoutEffect(() => {
    back.current?.focus({ preventScroll: true });
  }, []);
  useEffect(() => {
    const trigger = returnFocus.current;
    const address = window.location.href;
    return () => {
      // The conversation is no longer inert. Never take focus from a new page.
      if (
        window.location.href === address &&
        document.activeElement === document.body
      ) {
        trigger?.focus({ preventScroll: true });
      }
    };
  }, [returnFocus]);

  // Handle Escape before it can stop a reply in the underlying composer.
  useEffect(() => {
    const keyDown = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.defaultPrevented ||
        event.repeat ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        event.shiftKey ||
        composes(event) ||
        modalOpen() ||
        (event.target instanceof Element &&
          event.target !== document.body &&
          !page.current?.contains(event.target))
      )
        return;
      event.preventDefault();
      onBack();
    };
    document.addEventListener("keydown", keyDown);
    return () => {
      document.removeEventListener("keydown", keyDown);
    };
  }, [onBack]);

  return (
    <section
      ref={page}
      hidden={leaving}
      aria-label="Chat details"
      className={cn(
        `
          absolute inset-0 z-overlay scroll-pt-16 overflow-y-auto
          overscroll-contain bg-background
          data-edge-back:shadow-md
        `,
        entrance,
      )}
    >
      <header
        className="
          sticky top-0 z-sticky flex items-center bg-background
          max-lg:pane-header
          lg:gap-3 lg:titlebar-pt-3 lg:pr-6 lg:pb-3 lg:pl-5
        "
      >
        <Button
          ref={back}
          variant="ghost"
          size="icon"
          aria-label="Back to chat"
          className="
            max-lg:pane-back
            lg:-ml-2
          "
          onClick={onBack}
        >
          <ChevronLeft aria-hidden="true" className="size-5" />
        </Button>
        <h2 className="text-lg font-semibold">Chat details</h2>
      </header>
      <div
        className="
          mx-auto flex w-full thread-width flex-col gap-4 px-4 pt-3 safe-bottom
          sm:px-6
        "
      >
        <h3 className="text-xl font-semibold wrap-anywhere">
          <bdi>
            <PlainText text={title} strict />
          </bdi>
        </h3>
        {children}
      </div>
    </section>
  );
}
