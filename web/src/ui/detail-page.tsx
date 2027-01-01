import { ChevronLeftIcon } from "lucide-react";
import {
  useCallback,
  useContext,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal, flushSync } from "react-dom";

import { Button } from "./button";
import { cn } from "./cn";
import { DetailDialog } from "./detail-dialog";
import {
  DialogContext,
  DialogFooter,
  DiscardQuestion,
  ExitContext,
  PanelContext,
  useDiscard,
} from "./dialog";
import { movedOff, useStay } from "./leave";
import { clearSlide, paneSlide, startSlide } from "./paneSlide";
import { SettingsPage } from "./settings";
import { SettingsPagesContext, type SettingsPages } from "./settings-pages";
import { PhoneBar, SETTINGS_SCROLL } from "./settings-shell";
import { useEdgeBack } from "./useEdgeBack";

interface DetailPageProps {
  readonly title: string;
  /** Under the title, which a drawer shows to assistive technology only. */
  readonly description?: string | undefined;
  /** An icon button or a short one, such as one for more actions. */
  readonly action?: ReactNode;
  readonly onClose: () => void;
  /** Takes Escape instead while set, such as to take back a question. */
  readonly onEscape?: (() => void) | undefined;
  readonly returnFocus: RefObject<HTMLElement | null>;
  /** The address does not name it, so on a phone Back closes it alone. */
  readonly local?: boolean;
  /** Only its buttons close it as a drawer, not a press beside it. */
  readonly dismiss?: "free" | "buttons";
  /** Without an exit, for what shows or takes a secret; see `Dialog`. */
  readonly instant?: boolean;
  /** Whether leaving would lose what was changed in it; see `useUnsaved`. */
  readonly dirty?: boolean;
  /** It stays until what runs is answered. */
  readonly busy?: boolean;
  /** Buttons that stay in sight at its end, as of a `DialogFooter`. */
  readonly footer?: ReactNode;
  readonly children: ReactNode;
}

/**
 * The details of something, or a form about it, that may grow longer than the
 * screen: in Settings a page over the one it is opened from, which stays as it
 * was left, and elsewhere a drawer. Open for as long as it is rendered, like a
 * `DetailDialog`, also in a `DialogExit`; `onClose` runs however it is closed.
 *
 * Going anywhere else with unsaved changes, by its own way back, by Escape or
 * Back, or in the rail, asks first whether to discard them.
 */
export function DetailPage(props: DetailPageProps) {
  const shell = useContext(SettingsPagesContext);
  if (shell === null) {
    return (
      <DetailDialog
        {...props}
        size="drawer"
        description={props.description ?? props.title}
      />
    );
  }
  return shell.host === null ? null : (
    <ShellPage {...props} shell={shell} host={shell.host} />
  );
}

function ShellPage({
  shell,
  host,
  title,
  description,
  action,
  onClose,
  onEscape,
  returnFocus,
  local = false,
  dirty = false,
  busy = false,
  footer,
  children,
}: DetailPageProps & {
  readonly shell: SettingsPages;
  readonly host: HTMLElement;
}) {
  const { wide, pages, open } = shell;
  const id = useId();
  const pane = useRef<HTMLDivElement>(null);
  const { leaving } = useContext(DialogContext);
  const onLayer = useContext(ExitContext);
  /** How the last step back was taken, which decides whether it slides. */
  const gone = useRef<"button" | "moved" | null>(null);
  const at = pages.findIndex((page) => page.id === id);
  const covered = at !== -1 && at < pages.length - 1;

  const { keep, leave, release, unsaved, asking, answer, askedFrom } =
    useDiscard();
  // What is being saved is not lost by leaving.
  const held = dirty && !busy;
  useLayoutEffect(() => (held ? keep() : undefined), [held, keep]);
  const latest = useRef({ busy, leaving, onClose });
  useLayoutEffect(() => {
    latest.current = { busy, leaving, onClose };
  });
  const end = useCallback(() => {
    gone.current = "button";
    latest.current.onClose();
  }, []);
  const close = useCallback(() => {
    if (!latest.current.busy) leave(end);
  }, [leave, end]);
  useStay(
    {
      unsaved,
      release,
      leave: (go) => {
        leave(() => {
          if (local) onClose();
          go();
        });
      },
      covers: () => local && !wide,
    },
    !leaving,
  );

  const beneath = () => {
    const under = pages[(at === -1 ? pages.length : at) - 1];
    return under === undefined ? shell.beneath() : [under.element];
  };
  const arrive = useEffectEvent((element: HTMLElement) => {
    if (wide || shell.replaces() || paneSlide(false) === null) return;
    startSlide(element, beneath(), false, () => {
      clearSlide(element);
    });
  });
  const depart = useEffectEvent((element: HTMLElement) => {
    // Safari and Chrome on Android move the page with the finger themselves.
    const still =
      wide ||
      gone.current === "moved" ||
      (gone.current === null && movedOff()) ||
      paneSlide(true) === null;
    if (still) onLayer?.(false);
    else {
      startSlide(element, beneath(), true, () => {
        onLayer?.(false);
      });
    }
  });
  const back = useEffectEvent(() => {
    // Opened anew at once, as effects are in development.
    if (pane.current !== null && !latest.current.leaving) return;
    // Also where a browser closed it, the focus returns to what opened it,
    // unless it already went elsewhere.
    const focused = document.activeElement;
    if (
      focused === null ||
      focused === document.body ||
      pane.current?.contains(focused) === true ||
      // Of a question of this page, which goes with it.
      focused.closest('[data-slot="dialog-content"]') !== null
    ) {
      returnFocus.current?.focus({ preventScroll: true });
    }
  });

  useLayoutEffect(() => {
    onLayer?.(true);
    return () => {
      onLayer?.(false);
    };
  }, [onLayer]);
  // On top until it starts to leave: what is beneath can be used from then on.
  useLayoutEffect(() => {
    const element = pane.current;
    if (element === null) return;
    if (leaving) {
      depart(element);
      return () => {
        clearSlide(element);
      };
    }
    gone.current = null;
    const take = open({ id, element, close, end: local ? end : null });
    arrive(element);
    element
      .querySelector<HTMLElement>('[data-slot="settings-page-title"]')
      ?.focus({ preventScroll: true });
    return () => {
      clearSlide(element);
      take(() => {
        back();
      });
    };
  }, [id, leaving, local, open, close, end]);
  useEdgeBack(
    pane,
    !wide && !covered && !leaving && !busy,
    () => {
      if (unsaved()) {
        close();
        return;
      }
      gone.current = "moved";
      // A step back in history ends it a little later.
      if (pane.current !== null) pane.current.hidden = true;
      flushSync(onClose);
    },
    beneath,
  );

  const state = useMemo(
    () => ({
      open: !leaving,
      leaving,
      instant: false,
      onPresent: () => undefined,
      close,
      discard: end,
      keep,
      stay: { unsaved, release, leave },
      asking: asking && !leaving,
      answer,
      askedFrom,
    }),
    [
      leaving,
      close,
      end,
      keep,
      unsaved,
      release,
      leave,
      asking,
      answer,
      askedFrom,
    ],
  );
  const panel = useMemo(
    () => ({ size: "page" as const, sheet: !wide, closable: false }),
    [wide],
  );
  const over = useMemo(() => ({ ...shell, from: title }), [shell, title]);

  return createPortal(
    <DialogContext value={state}>
      <ExitContext value={null}>
        <PanelContext value={panel}>
          <div
            ref={pane}
            data-slot="settings-detail-page"
            aria-hidden={covered || leaving || undefined}
            aria-busy={busy || undefined}
            inert={leaving || (covered && !wide)}
            // Its keys and presses are not those of the row it is opened from,
            // around it in React.
            onClick={(event) => {
              event.stopPropagation();
            }}
            onKeyDown={(event) => {
              event.stopPropagation();
              if (
                !event.currentTarget.contains(event.target as Node) ||
                shell.onKey(event) ||
                event.key !== "Escape" ||
                event.defaultPrevented ||
                event.repeat ||
                event.nativeEvent.isComposing
              ) {
                return;
              }
              event.preventDefault();
              if (
                event.target instanceof Element &&
                event.target.closest("[data-settings-escape]") !== null
              ) {
                return;
              }
              if (onEscape === undefined) close();
              else onEscape();
            }}
            className={cn(
              `
                edge-back-over flex min-h-0 min-w-0 flex-1 flex-col
                data-edge-back:shadow-md
                max-md:absolute max-md:inset-0 max-md:bg-background
                max-md:pane-layer
              `,
              wide && covered && "hidden",
            )}
          >
            {wide ? null : (
              <PhoneBar
                title={title}
                back={shell.from}
                action={action}
                onBack={close}
              />
            )}
            <div
              data-slot="settings-scroll"
              tabIndex={-1}
              className={cn(
                SETTINGS_SCROLL,
                wide && "motion-safe:animate-fade-in",
              )}
            >
              {wide ? (
                <div className="mx-auto mb-2 flex w-full settings-page">
                  <Button
                    variant="ghost"
                    size="sm"
                    className="-ml-3"
                    onClick={close}
                  >
                    <ChevronLeftIcon aria-hidden="true" className="size-4" />
                    {shell.from}
                  </Button>
                </div>
              ) : null}
              <SettingsPage
                title={title}
                description={description}
                action={wide ? action : undefined}
              >
                <SettingsPagesContext value={over}>
                  {children}
                </SettingsPagesContext>
                {footer === undefined || footer === null ? null : (
                  <DialogFooter>{footer}</DialogFooter>
                )}
              </SettingsPage>
            </div>
            <DiscardQuestion
              onCloseAutoFocus={(event) => {
                event.preventDefault();
                const from = askedFrom.current;
                if (
                  from instanceof HTMLElement &&
                  (!latest.current.leaving || !pane.current?.contains(from))
                ) {
                  from.focus({ preventScroll: true });
                }
              }}
            />
          </div>
        </PanelContext>
      </ExitContext>
    </DialogContext>,
    host,
  );
}
