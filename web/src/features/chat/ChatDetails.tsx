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

import { useT } from "../../i18n";
import {
  Badge,
  Button,
  cn,
  composes,
  modalOpen,
  useEdgeBack,
  usePaneSlide,
  usePaneStep,
  type MenuEvent,
  type PaneSlide,
} from "../../ui";
import {
  useChatDetailsHistory,
  usePageRevealed,
  usePageShown,
} from "../shell/navigation";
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
  onMenu,
}: {
  readonly avatar: ReactNode;
  readonly name: string;
  readonly subtitle?: ReactNode;
  readonly badge?: ReactNode;
  /** Opens its quick actions, on a right click or a long press. */
  readonly onMenu?: ((event: MenuEvent) => void) | undefined;
}) {
  return (
    <li
      onContextMenu={onMenu}
      onTouchStart={onMenu}
      className="
        relative flex items-center gap-3 py-3
        before:pointer-events-none before:absolute before:top-0 before:right-0
        before:left-10 before:ml-3 before:border-t before:border-border/50
        group-first/members:first:before:hidden
        data-held:select-none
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

interface DetailsProps {
  readonly title: string;
  readonly avatar: ReactNode;
  readonly summary: ReactNode;
  readonly children: ReactNode;
  readonly onBack: () => void;
  readonly returnFocus: RefObject<HTMLButtonElement | null>;
}

/**
 * A page over the still-mounted conversation, not a dialog over the
 * workspace. That is what comes right before it, a box or `contents`. On a
 * narrow screen it stays mounted, inert, until it has slid off.
 */
export function ChatDetails({
  open,
  ...props
}: DetailsProps & { readonly open: boolean }) {
  const wide = useWide();
  const shown = usePageShown();
  // The browser goes back a little after a finger has moved the page off.
  const [swiped, setSwiped] = useState(false);
  if (swiped && !open) setSwiped(false);
  const { slide, leaving, end } = usePaneStep(open, !wide && !shown && !swiped);
  if (!open && !leaving) return null;
  return (
    <DetailsPage
      {...props}
      wide={wide}
      slide={slide}
      leaving={leaving}
      swiped={swiped}
      onSwiped={() => {
        setSwiped(true);
      }}
      onSlideEnd={end}
    />
  );
}

/** The boxes of the conversation, under the page. */
function boxesUnder(page: HTMLElement | null): HTMLElement[] {
  const under = page?.previousElementSibling;
  if (!(under instanceof HTMLElement)) return [];
  return getComputedStyle(under).display === "contents"
    ? [...under.children].filter((child) => child instanceof HTMLElement)
    : [under];
}

function DetailsPage({
  title,
  avatar,
  summary,
  children,
  onBack,
  returnFocus,
  wide,
  slide,
  leaving,
  swiped,
  onSwiped,
  onSlideEnd,
}: DetailsProps & {
  readonly wide: boolean;
  readonly slide: PaneSlide | null;
  readonly leaving: boolean;
  readonly swiped: boolean;
  readonly onSwiped: () => void;
  readonly onSlideEnd: () => void;
}) {
  const t = useT();
  const page = useRef<HTMLElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const revealed = usePageRevealed();
  const [fades] = useState(wide && !revealed);
  const beneath = () => boxesUnder(page.current);
  usePaneSlide(page, beneath, slide, onSlideEnd);
  useEdgeBack(
    page,
    !wide && !leaving && !swiped,
    () => {
      // Don't snap back into view while waiting for the browser to go back.
      flushSync(onSwiped);
      onBack();
    },
    beneath,
  );

  useLayoutEffect(() => {
    back.current?.focus({ preventScroll: true });
  }, []);
  useEffect(() => {
    if (leaving) return;
    const trigger = returnFocus.current;
    const address = window.location.href;
    const section = page.current;
    return () => {
      // The conversation is no longer inert. Never take focus from a new page.
      const focused = document.activeElement;
      if (
        window.location.href === address &&
        (focused === document.body || section?.contains(focused) === true)
      ) {
        trigger?.focus({ preventScroll: true });
      }
    };
  }, [returnFocus, leaving]);

  // Handle Escape before it can stop a reply in the underlying composer.
  useEffect(() => {
    if (leaving) return;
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
  }, [onBack, leaving]);

  return (
    <section
      ref={page}
      hidden={swiped}
      inert={leaving}
      aria-hidden={leaving || undefined}
      aria-label={t("chat.menu.details")}
      className={cn(
        `
          absolute inset-0 z-overlay scroll-pt-16 overflow-y-auto
          overscroll-contain bg-sidebar
          data-edge-back:shadow-md
          max-lg:detail-edges max-lg:edge-top max-lg:edge-right max-lg:edge-left
        `,
        fades && "motion-safe:animate-fade-in",
      )}
    >
      <header
        className="
          sticky top-0 z-sticky flex items-center bg-sidebar
          max-lg:pane-header
          lg:window-drag lg:gap-2 lg:py-2 lg:pr-6 lg:pane-lead
        "
        data-tauri-drag-region="deep"
      >
        <Button
          ref={back}
          variant="ghost"
          size="icon"
          aria-label={t("chat.details.back")}
          className="max-lg:pane-back"
          onClick={onBack}
        >
          <ChevronLeft aria-hidden="true" className="size-5" />
        </Button>
        <h2
          className="
            flex items-center text-lg font-semibold
            max-lg:min-h-10
          "
        >
          {t("chat.menu.details")}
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
