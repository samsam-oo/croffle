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

import { Badge, Button, cn, composes, modalOpen, useEdgeBack } from "../../ui";
import { useChatDetailsHistory, usePageRevealed } from "../shell/navigation";
import { useWide } from "../shell/useWide";
import { PlainText } from "./PlainText";

export function useChatDetails() {
  const { open, history } = useChatDetailsHistory();
  return { open, show: history.show, close: history.close };
}

export function DetailList({
  title,
  label,
  action,
  children,
  footer,
}: {
  readonly title: string;
  readonly label: string;
  readonly action?: ReactNode;
  readonly children: ReactNode;
  readonly footer?: ReactNode;
}) {
  return (
    <section>
      <h3 className="mb-2 px-4 text-base font-semibold text-muted-foreground">
        {title}
      </h3>
      <div className="rounded-2xl bg-background">
        {action}
        <ul aria-label={label} className="group/members px-4">
          {children}
        </ul>
      </div>
      {footer ? (
        <div className="mt-2 px-4 text-base wrap-anywhere text-muted-foreground">
          {footer}
        </div>
      ) : null}
    </section>
  );
}

export function DetailMember({
  avatar,
  name,
  subtitle,
  badge,
}: {
  readonly avatar: ReactNode;
  readonly name: string;
  readonly subtitle?: ReactNode;
  readonly badge?: ReactNode;
}) {
  return (
    <li
      className="
        relative flex items-center gap-3 py-3
        before:pointer-events-none before:absolute before:top-0 before:right-0
        before:left-10 before:ml-3 before:border-t before:border-border/50
        group-first/members:first:before:hidden
      "
    >
      {avatar}
      <div className="min-w-0 flex-1 wrap-anywhere">
        <bdi className="text-lg font-medium">
          <PlainText text={name} strict />
        </bdi>
        {subtitle ? (
          <div className="text-base text-muted-foreground">{subtitle}</div>
        ) : null}
      </div>
      {badge ? (
        <>
          {" "}
          <Badge
            variant="secondary"
            className="rounded-full text-muted-foreground"
          >
            {badge}
          </Badge>
        </>
      ) : null}
    </li>
  );
}

/** A page over the still-mounted conversation, not a dialog over the workspace. */
export function ChatDetails({
  title,
  avatar,
  summary,
  children,
  onBack,
  returnFocus,
}: {
  readonly title: string;
  readonly avatar: ReactNode;
  readonly summary: ReactNode;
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
          overscroll-contain bg-sidebar
          data-edge-back:shadow-md
          max-lg:detail-edges max-lg:edge-top max-lg:edge-right max-lg:edge-left
        `,
        entrance,
      )}
    >
      <header
        className="
          sticky top-0 z-sticky flex items-center bg-sidebar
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
        <h2 className="flex min-h-10 items-center text-lg font-semibold">
          Chat details
        </h2>
      </header>
      <div
        className="
          mx-auto flex w-full recipient-width flex-col gap-6 px-4 pt-3
          safe-bottom
        "
      >
        <div className="flex flex-col items-center text-center wrap-anywhere">
          <div
            className="
              p-4
              *:scale-180
            "
          >
            {avatar}
          </div>
          <h3 className="mt-3 text-xl font-semibold tracking-tight text-balance">
            <bdi>
              <PlainText text={title} strict />
            </bdi>
          </h3>
          <div className="mt-1 text-base text-muted-foreground">{summary}</div>
        </div>
        {children}
      </div>
    </section>
  );
}
