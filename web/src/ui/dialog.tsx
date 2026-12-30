import * as DialogPrimitive from "@radix-ui/react-dialog";
import { XIcon, ZoomInIcon, ZoomOutIcon } from "lucide-react";
import {
  createContext,
  useCallback,
  useContext,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type {
  ComponentProps,
  KeyboardEvent,
  PointerEvent,
  ReactNode,
  Ref,
} from "react";

import { t } from "../i18n";
import { Button } from "./button";
import { cn } from "./cn";
import { Hold } from "./hold";
import { useImageZoom } from "./useImageZoom";
import { WindowDragStrip } from "./window-drag-strip";

interface DialogState {
  readonly open: boolean;
  /** Closed, but still there until its exit ends. */
  readonly leaving: boolean;
  /** Has no exit. */
  readonly instant: boolean;
  /** Told when the dialog's layer comes and goes. */
  readonly onPresent: (present: boolean) => void;
}

/** The nearest dialog around. */
const DialogContext = createContext<DialogState>({
  open: true,
  leaving: false,
  instant: false,
  onPresent: () => undefined,
});

/** Tells a `DialogExit` when the layer of the dialog right in it is gone. */
const ExitContext = createContext<DialogState["onPresent"] | null>(null);

/**
 * Whether the dialog around is on its way out. What it shows is then its
 * last look: whatever follows something outside, such as the address, must
 * hold still until it is gone.
 */
export function useDialogLeaving(): boolean {
  return useContext(DialogContext).leaving;
}

/**
 * Follows a layer that stays for its exit after `open` ends. `turn` changes
 * when it opens again before that: as a key it makes that a fresh opening,
 * like any other, with nothing left of what was typed before.
 */
function useExit(open: boolean, instant = false) {
  const [present, setPresent] = useState(false);
  const [last, setLast] = useState({ open, turn: 0 });
  if (last.open !== open) {
    setLast({ open, turn: open && present ? last.turn + 1 : last.turn });
  }
  return {
    leaving: present && !open && !instant,
    turn: last.turn,
    setPresent,
  };
}

/**
 * Dialog root. Uncontrolled (`defaultOpen`) or controlled (`open` +
 * `onOpenChange`). Radix provides the focus trap, Escape and outside-click
 * dismissal, hiding the rest of the page from assistive technology, and focus
 * return to the trigger; tokens.css locks page scrolling while a
 * `DialogContent` or `SettingsDialogContent` is open.
 *
 * Once closed, the layer plays its exit and only then unmounts. All of that
 * ends right away though, as if it were gone: it is `inert`, the focus is
 * back, Escape goes to the layer below, and the page can be used. Everything
 * inside stays as it was last rendered open, so the state it shows may be
 * cleared with the same update that closes it. Dialogs inside close with it.
 * A caller that stops rendering the whole dialog wraps it in `DialogExit`.
 */
export function Dialog({
  open: openProp,
  defaultOpen = false,
  onOpenChange,
  instant = false,
  children,
  ...props
}: Omit<ComponentProps<typeof DialogPrimitive.Root>, "modal"> & {
  /**
   * Has no exit: nothing of it is left in the page once it closes, also when
   * a window around it leaves. For what shows or takes a secret, and for
   * content that moves to another place.
   */
  readonly instant?: boolean | undefined;
}) {
  const around = useContext(DialogContext).leaving;
  const onLayer = useContext(ExitContext);
  const [own, setOwn] = useState(defaultOpen);
  const open = (openProp ?? own) && !around;
  const { leaving, turn, setPresent } = useExit(open, instant);
  const onPresent = useCallback(
    (present: boolean) => {
      setPresent(present);
      onLayer?.(present);
    },
    [setPresent, onLayer],
  );
  const state = useMemo(
    () => ({ open, leaving: leaving || around, instant, onPresent }),
    [open, leaving, around, instant, onPresent],
  );
  return (
    <DialogPrimitive.Root
      data-slot="dialog"
      open={open}
      onOpenChange={(next) => {
        setOwn(next);
        onOpenChange?.(next);
      }}
      {...props}
    >
      <DialogContext value={state}>
        <ExitContext value={null}>
          <Hold key={turn} still={leaving}>
            {children}
          </Hold>
        </ExitContext>
      </DialogContext>
    </DialogPrimitive.Root>
  );
}

/**
 * For a dialog that is open for as long as it is rendered: keeps the last
 * one, closed, until its exit ends once `children` is null or false.
 */
export function DialogExit({ children }: { readonly children: ReactNode }) {
  const around = useContext(DialogContext);
  const shown = children !== null && children !== false;
  const { leaving, turn, setPresent } = useExit(shown);
  const state = useMemo(
    () => (leaving ? { ...around, leaving } : around),
    [leaving, around],
  );
  return (
    <DialogContext value={state}>
      <ExitContext value={setPresent}>
        <Hold key={turn} still={leaving}>
          {children}
        </Hold>
      </ExitContext>
    </DialogContext>
  );
}

/** Opens the dialog. Use `asChild` to render a `Button`. */
export function DialogTrigger(
  props: ComponentProps<typeof DialogPrimitive.Trigger>,
) {
  return <DialogPrimitive.Trigger data-slot="dialog-trigger" {...props} />;
}

/** Closes the dialog. Use `asChild` to render a `Button`. */
export function DialogClose(
  props: ComponentProps<typeof DialogPrimitive.Close>,
) {
  return <DialogPrimitive.Close data-slot="dialog-close" {...props} />;
}

export type DialogContentProps = ComponentProps<
  typeof DialogPrimitive.Content
> & {
  /** Accessible name of the built-in close button. */
  closeLabel?: string;
};

export type BottomSheetContentProps = Omit<DialogContentProps, "closeLabel"> & {
  /** Called when the user swipes down on the sheet's handle. */
  onDismiss: () => void;
};

/**
 * The page is free as soon as a dialog closes, not when its layer is gone:
 * nothing in the layer keeps the focus, and what Radix hid from assistive
 * technology shows again, unless another open dialog covers it too. Radix
 * still takes back its own marks later; that then changes nothing.
 */
function release(layer: HTMLElement): void {
  const focused = document.activeElement;
  if (focused instanceof HTMLElement && layer.contains(focused)) {
    // As when a focused field is removed, its handlers do not hear of it:
    // they could save what closing discards.
    const quiet = (event: FocusEvent) => {
      event.stopPropagation();
    };
    layer.addEventListener("focusout", quiet);
    focused.blur();
    layer.removeEventListener("focusout", quiet);
  }
  const open = Array.from(
    document.querySelectorAll(
      '[data-slot="dialog-content"][data-state="open"]',
    ),
  );
  for (const element of document.body.children) {
    if (
      element.matches('#root, [data-slot="dialog-overlay"]') &&
      open.every((panel) => element.contains(panel))
    ) {
      element.removeAttribute("aria-hidden");
    }
  }
}

/**
 * Notes where `panel` and its layer are right before they start to leave, so
 * that an entrance cut short does not jump to its end first, and a sheet
 * that a finger drags goes on from there. Read by the exits in tokens.css.
 */
function markLeave(panel: HTMLElement): void {
  const style = getComputedStyle(panel);
  const translate = style.getPropertyValue("translate");
  const layer = panel.parentElement;
  const scrim =
    layer?.querySelector<HTMLElement>(':scope > [data-slot="dialog-scrim"]') ??
    layer;
  const shade = scrim ? getComputedStyle(scrim).opacity : "";
  panel.style.setProperty("--leave-transform", style.transform);
  panel.style.setProperty("--leave-opacity", style.opacity);
  if (translate !== "" && translate !== "none") {
    panel.style.setProperty("transition", "none");
    panel.style.setProperty("translate", translate);
  }
  scrim?.style.setProperty("--leave-opacity", shade);
}

/**
 * The scrim in a portal. It is a plain element rather than
 * `DialogPrimitive.Overlay`, whose scroll lock injects `<style>` elements that
 * the engine's Content Security Policy refuses; tokens.css locks page
 * scrolling through this element's `data-slot` instead. It covers the page's
 * window drag strip, so it brings its own; a press there moves the window
 * and never counts as one outside the dialog, which would dismiss it.
 *
 * Radix keeps it mounted while its own animation runs after closing, and
 * everything in it for as long. Around a sheet it only waits; the scrim is
 * then a `SheetScrim` inside.
 */
function DialogScrim(props: {
  readonly className: string;
  readonly children: ReactNode;
}) {
  const { open, instant } = useContext(DialogContext);
  if (instant && !open) return null;
  return (
    <DialogPrimitive.Portal>
      <DialogLayer {...props} />
    </DialogPrimitive.Portal>
  );
}

function DialogLayer({
  ref,
  className,
  children,
}: {
  /** From Radix, which follows the layer's animation with it. */
  readonly ref?: Ref<HTMLDivElement | null>;
  readonly className: string;
  readonly children: ReactNode;
}) {
  const { open, onPresent } = useContext(DialogContext);
  const layer = useRef<HTMLDivElement>(null);
  useImperativeHandle<HTMLDivElement | null, HTMLDivElement | null>(
    ref,
    () => layer.current,
    [],
  );
  useLayoutEffect(() => {
    onPresent(true);
    return () => {
      onPresent(false);
    };
  }, [onPresent]);
  useLayoutEffect(() => {
    if (!open && layer.current !== null) release(layer.current);
  }, [open]);
  return (
    <div
      ref={layer}
      data-slot="dialog-overlay"
      data-state={open ? "open" : "closed"}
      inert={!open}
      className={cn(
        // A pane that a finger has already moved off leaves without an exit.
        `
          group/layer pointer-events-auto fixed inset-0 z-overlay flex
          has-data-swiped:hidden
        `,
        className,
      )}
    >
      {children}
      <WindowDragStrip
        onPointerDown={(event) => {
          event.stopPropagation();
        }}
      />
    </div>
  );
}

/** Dims the page under a sheet, which stays opaque while both move. */
function SheetScrim({ className }: { readonly className: string }) {
  return (
    <div
      data-slot="dialog-scrim"
      className={cn(
        `
          fixed inset-0 bg-overlay
          motion-safe:animate-fade-in
        `,
        className,
      )}
    />
  );
}

/**
 * The panel, in Radix's terms the content. It lets go of its element once
 * closed: Radix then ends the focus scope, which returns the focus, and the
 * layer that takes Escape and presses outside, although the element stays
 * for its exit.
 */
function Panel({
  ref,
  ...props
}: ComponentProps<typeof DialogPrimitive.Content>) {
  return (
    <DialogPrimitive.Content
      data-slot="dialog-content"
      forceMount
      asChild
      {...props}
    >
      <PanelElement ref={ref}>{props.children}</PanelElement>
    </DialogPrimitive.Content>
  );
}

function PanelElement({ ref, ...props }: ComponentProps<"div">) {
  const { open } = useContext(DialogContext);
  const attach = useCallback(
    (panel: HTMLDivElement) => {
      const detach = typeof ref === "function" ? ref(panel) : undefined;
      if (typeof ref === "object" && ref !== null) ref.current = panel;
      return () => {
        markLeave(panel);
        if (typeof detach === "function") detach();
        else if (typeof ref === "function") ref(null);
        else if (ref) ref.current = null;
      };
    },
    [ref],
  );
  return <div {...props} ref={open ? attach : undefined} />;
}

/** Keep the portal, focus scope and form mounted when the layout changes. */
function DialogPanel({
  className,
  children,
  onDismiss,
  ...props
}: ComponentProps<typeof DialogPrimitive.Content> & {
  onDismiss?: (() => void) | undefined;
}) {
  return (
    <DialogScrim
      className={cn(
        onDismiss
          ? `
            overflow-hidden edge-top
            motion-safe:state-closed:animate-sheet-hold
          `
          : `
            animate-fade-in overflow-y-auto overscroll-contain edge-top
            edge-bottom bg-overlay px-4 pt-4 safe-bottom
            motion-safe:state-closed:animate-fade-out
          `,
      )}
    >
      {onDismiss && (
        <SheetScrim
          className="
            motion-safe:group-state-closed/layer:animate-sheet-fade-out
          "
        />
      )}
      <Panel
        data-variant={onDismiss ? "bottom-sheet" : undefined}
        className={cn(
          onDismiss
            ? `
              relative z-modal mt-auto flex max-h-full min-h-0 w-full shrink-0
              flex-col overflow-hidden rounded-t-2xl edge-right edge-bottom
              edge-left bg-surface-raised text-foreground
              motion-safe:animate-sheet-in motion-safe:transition-transform
              motion-safe:state-closed:animate-sheet-out
            `
            : `
              relative z-modal m-auto flex w-full min-w-0 animate-dialog-in
              flex-col gap-5 rounded-2xl bg-surface-raised p-6 wrap-break-word
              text-foreground
              sm:w-2/3
              md:w-3/5
              lg:w-2/5
              xl:w-1/3
              motion-safe:state-closed:animate-dialog-out
            `,
          className,
        )}
        {...props}
      >
        {onDismiss && <SheetHandle onDismiss={onDismiss} />}
        {children}
      </Panel>
    </DialogScrim>
  );
}

function PanelClose({
  label,
  sheet = false,
  disabled,
}: {
  label: string;
  sheet?: boolean;
  disabled?: boolean;
}) {
  return (
    <DialogPrimitive.Close asChild>
      <Button
        variant="ghost"
        size="icon"
        aria-label={label}
        data-dialog-close=""
        disabled={disabled}
        // Larger on touch, so further out: the icon stays level with the
        // title and in line with the content's edge.
        className={cn(
          "absolute",
          sheet
            ? `
              top-2 right-2
              pointer-coarse:top-0 pointer-coarse:right-0
            `
            : `
              top-4 right-4
              pointer-coarse:top-2 pointer-coarse:right-2
            `,
        )}
      >
        <XIcon aria-hidden="true" className="size-4" />
      </Button>
    </DialogPrimitive.Close>
  );
}

/**
 * The dialog panel, rendered in a portal over a scrim. The scrim is also the
 * scroll container, so tall content scrolls instead of being clipped; a
 * pointer press on it dismisses the dialog. Always include a `DialogTitle`
 * and a `DialogDescription`.
 */
export function DialogContent({
  children,
  closeLabel = t("common.close"),
  closeDisabled = false,
  ...props
}: DialogContentProps & { closeDisabled?: boolean }) {
  return (
    <DialogPanel {...props}>
      {children}
      <PanelClose label={closeLabel} disabled={closeDisabled} />
    </DialogPanel>
  );
}

/**
 * A creation form in a regular dialog on wide screens (`className` applies
 * there only), or a compact sheet. Even when the keyboard leaves too little
 * room for the header and actions together, the whole body can scroll.
 */
export function CreationDialogContent({
  wide,
  onDismiss,
  children,
  className,
  closeLabel = t("common.close"),
  ...props
}: DialogContentProps & { wide: boolean; onDismiss: () => void }) {
  const busy = props["aria-busy"] === true || props["aria-busy"] === "true";
  return (
    <DialogPanel
      {...props}
      onDismiss={wide ? undefined : onDismiss}
      className={cn(
        wide
          ? className
          : `
            detail-sheet-height wrap-break-word
            focus:outline-none
          `,
      )}
      onOpenAutoFocus={(event) => {
        props.onOpenAutoFocus?.(event);
        // A tap opens the sheet without summoning the software keyboard.
        if (
          !wide &&
          !event.defaultPrevented &&
          document.documentElement.hasAttribute("data-touch-focus") &&
          event.currentTarget instanceof HTMLElement
        ) {
          event.preventDefault();
          event.currentTarget.focus({ preventScroll: true });
        }
      }}
      onEscapeKeyDown={(event) => {
        if (busy) event.preventDefault();
        props.onEscapeKeyDown?.(event);
      }}
      onInteractOutside={(event) => {
        if (busy) event.preventDefault();
        props.onInteractOutside?.(event);
      }}
    >
      <div
        className="
          relative flex min-h-0 scroll-bottom flex-col gap-4 overflow-y-auto
          overscroll-contain px-4 pt-3
          lg:contents
        "
      >
        {children}
        <PanelClose label={closeLabel} sheet={!wide} disabled={busy} />
      </div>
    </DialogPanel>
  );
}

/**
 * A full-height panel on the right, full screen on phones. The caller
 * supplies the title and close action, and clears the home indicator at
 * the end of its scrolling region or below its fixed actions.
 */
export function SideSheetContent({
  children,
  ...props
}: Omit<ComponentProps<typeof DialogPrimitive.Content>, "className">) {
  return (
    <DialogScrim
      className="
        overflow-hidden
        motion-safe:state-closed:animate-sheet-side-hold
      "
    >
      <SheetScrim
        className="
          motion-safe:group-state-closed/layer:animate-sheet-side-fade-out
        "
      />
      <Panel
        data-variant="side-sheet"
        className="
          relative z-modal ml-auto app-viewport flex w-full min-w-0 flex-col
          overflow-hidden edge-top edge-right edge-bottom edge-left
          bg-background text-foreground
          focus:outline-none
          motion-safe:animate-pane-in
          md:side-sheet-width md:rounded-l-2xl
          motion-safe:state-closed:animate-pane-out
        "
        {...props}
      >
        {children}
      </Panel>
    </DialogScrim>
  );
}

/**
 * A bottom-anchored sheet with a draggable handle and Radix's normal
 * Escape/backdrop dismissal. The handle alone captures pointer input, keeping
 * the sheet body available for its own scrolling and controls. The caller
 * places `scroll-bottom` on the final scroller or `safe-bottom` below fixed
 * actions. The sheet's surface runs on behind the keyboard, whose corners may
 * be round; its content ends above. A height set on it includes that part.
 */
export function BottomSheetContent(props: BottomSheetContentProps) {
  return <DialogPanel {...props} />;
}

function SheetHandle({
  onDismiss,
}: Pick<BottomSheetContentProps, "onDismiss">) {
  const drag = useRef<{
    pointerId: number;
    startY: number;
    offset: number;
  } | null>(null);
  const dismiss = useRef(onDismiss);
  useLayoutEffect(() => {
    dismiss.current = onDismiss;
  }, [onDismiss]);
  // Chromium takes a flung swipe as a fling even where `touch-action` is
  // none, and the next tap then only stops it, without a click. Canceling the
  // swipe's moves prevents that; React's own touchmove listener is passive.
  const handle = useCallback((element: HTMLDivElement) => {
    const keepNextTap = (event: TouchEvent) => {
      if (
        drag.current !== null &&
        event.touches.length === 1 &&
        event.cancelable
      ) {
        event.preventDefault();
      }
    };
    const panel = element.parentElement;
    element.addEventListener("touchmove", keepNextTap, { passive: false });
    return () => {
      element.removeEventListener("touchmove", keepNextTap);
      // A resize can remove the handle mid-swipe but leave the panel open.
      if (drag.current) {
        panel?.style.removeProperty("transition");
        panel?.style.removeProperty("translate");
        drag.current = null;
      }
    };
  }, []);

  const startDrag = (event: PointerEvent<HTMLDivElement>) => {
    const panel = event.currentTarget.parentElement;
    if (
      !panel ||
      event.button !== 0 ||
      !event.isPrimary ||
      drag.current ||
      panel.getAttribute("aria-busy") === "true"
    ) {
      return;
    }
    // Catch a returning sheet where it is. Its translate is only ever vertical
    // and in pixels; the entrance animation uses transform independently.
    const translate = getComputedStyle(panel).getPropertyValue("translate");
    drag.current = {
      pointerId: event.pointerId,
      startY: event.clientY,
      offset: Number.parseFloat(translate.split(" ")[1] ?? "0"),
    };
    event.currentTarget.setPointerCapture(event.pointerId);
    panel.style.setProperty("transition", "none");
    panel.style.setProperty("translate", translate);
  };

  const moveDrag = (event: PointerEvent<HTMLDivElement>) => {
    const held = drag.current;
    if (held?.pointerId !== event.pointerId) return;
    const distance = Math.max(0, held.offset + event.clientY - held.startY);
    event.currentTarget.parentElement?.style.setProperty(
      "translate",
      `0 ${String(distance)}px`,
    );
  };

  const endDrag = (event: PointerEvent<HTMLDivElement>) => {
    const panel = event.currentTarget.parentElement;
    const held = drag.current;
    if (!panel || held?.pointerId !== event.pointerId) return;
    drag.current = null;
    // Closed meanwhile, such as with Escape: it leaves from where it is held.
    if (panel.dataset["state"] === "closed") return;
    const dismissed =
      event.type === "pointerup" &&
      event.clientY - held.startY >= 56 &&
      panel.getAttribute("aria-busy") !== "true";
    if (!dismissed) {
      panel.style.removeProperty("transition");
      panel.style.removeProperty("translate");
      return;
    }
    // Let go where the finger did. The exit starts there (`markLeave`), also
    // when the caller closes a moment later, as by going back in history.
    // Where it declines, the sheet returns to rest after this wait.
    getComputedStyle(panel).getPropertyValue("translate");
    panel.style.removeProperty("transition");
    panel.style.setProperty("transition-delay", "100ms");
    panel.style.removeProperty("translate");
    dismiss.current();
  };

  return (
    <div
      ref={handle}
      aria-hidden="true"
      className="
        flex h-5 w-full shrink-0 touch-none items-center justify-center
      "
      onPointerDown={startDrag}
      onPointerMove={moveDrag}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onLostPointerCapture={endDrag}
    >
      <span className="h-1 w-10 rounded-full bg-muted-foreground/50" />
    </div>
  );
}

type ImageDialogContentProps = Omit<
  ComponentProps<typeof DialogPrimitive.Content>,
  "className"
> & {
  /** The picture; while there is none, `children` stand in for it. */
  src: string | undefined;
  alt: string;
  controls?: ReactNode;
};

/**
 * An image over the dimmed page, without a frame: at its own size, or smaller
 * to fit. A wheel, a pinch, the zoom buttons, and the +, - and 0 keys zoom it,
 * and a drag moves it while enlarged. A tap on the picture or around it closes
 * it. The buttons in `controls` float over it, clear of the safe areas, and do
 * not close it; one without a position of its own stands in the middle. The
 * focus starts on the dialog itself, so no button is marked and Enter or Space
 * does not close it right away. Always include a `DialogTitle` and a
 * `DialogDescription`, both `sr-only`.
 */
export function ImageDialogContent(props: ImageDialogContentProps) {
  return (
    <DialogScrim
      className="
        animate-fade-in edge-bottom bg-image-overlay
        motion-safe:state-closed:animate-fade-out
      "
    >
      <ImageDialogPanel {...props} />
    </DialogScrim>
  );
}

/** A button that stays readable over any picture. */
const FLOATING = `
  bg-monitor/60 text-monitor-foreground
  hover:bg-monitor/80 hover:text-monitor-foreground
  focus-visible:inset-ring-2 focus-visible:inset-ring-monitor-foreground
  focus-visible:outline-transparent
  active:bg-monitor active:text-monitor-foreground
  aria-disabled:cursor-not-allowed aria-disabled:opacity-50
`;

/** Mounted only while the dialog is open, so each opening starts unzoomed. */
function ImageDialogPanel({
  src,
  alt,
  children,
  controls,
  onKeyDown,
  ...props
}: ImageDialogContentProps) {
  const close = useRef<HTMLButtonElement>(null);
  const { stage, image, zoomIn, zoomOut, reset, canZoomIn, canZoomOut } =
    useImageZoom(src);

  // Two images of one message can be the same file, so the same `src`.
  useLayoutEffect(() => {
    reset();
  }, [alt, reset]);

  const zoomByKey = (event: KeyboardEvent<HTMLDivElement>) => {
    onKeyDown?.(event);
    if (
      src === undefined ||
      event.defaultPrevented ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    ) {
      return;
    }
    // On many layouts = is the + key without Shift.
    switch (event.key) {
      case "+":
      case "=":
        zoomIn();
        break;
      case "-":
        zoomOut();
        break;
      case "0":
        reset();
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  return (
    <Panel
      data-variant="image-preview"
      className="
        absolute inset-0 z-modal text-monitor-foreground
        focus-visible:outline-none
      "
      onKeyDown={zoomByKey}
      onOpenAutoFocus={(event) => {
        event.preventDefault();
        const panel = event.currentTarget;
        if (panel instanceof HTMLElement) {
          panel.focus({ preventScroll: true });
        }
      }}
      {...props}
    >
      {/* Beside the controls, not around them: a press that slides off one
          of them onto the picture does not close it either. */}
      <div
        {...stage}
        className={cn(
          `
            absolute inset-0 flex touch-none items-center justify-center
            overflow-clip select-none
          `,
          canZoomOut
            ? `
              cursor-grab
              active:cursor-grabbing
            `
            : "cursor-pointer",
        )}
        onClick={(event) => {
          if (!event.defaultPrevented) {
            close.current?.click();
          }
        }}
      >
        {children}
        {src === undefined ? null : (
          <img
            key={src}
            ref={image}
            src={src}
            alt={alt}
            draggable={false}
            className="image-fit"
          />
        )}
      </div>
      <div
        className="
          pointer-events-none absolute inset-0 flex items-center justify-center
          edge-top edge-right edge-left
          *:pointer-events-auto
        "
      >
        {controls}
        {/* Close comes first for the keyboard, and stands in the corner. */}
        <div
          className="
            absolute top-4 right-4 flex flex-row-reverse gap-1
            pointer-coarse:top-2 pointer-coarse:right-2
          "
        >
          <DialogPrimitive.Close ref={close} asChild>
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("common.close")}
              data-dialog-close=""
              className={cn(FLOATING)}
            >
              <XIcon aria-hidden="true" className="size-5" />
            </Button>
          </DialogPrimitive.Close>
          {src === undefined ? null : (
            <>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("ui.zoomIn")}
                aria-disabled={!canZoomIn || undefined}
                onClick={zoomIn}
                className={cn(FLOATING)}
              >
                <ZoomInIcon aria-hidden="true" className="size-5" />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("ui.zoomOut")}
                aria-disabled={!canZoomOut || undefined}
                onClick={zoomOut}
                className={cn(FLOATING)}
              >
                <ZoomOutIcon aria-hidden="true" className="size-5" />
              </Button>
            </>
          )}
        </div>
      </div>
    </Panel>
  );
}

/**
 * The Settings window variant of the dialog panel, used only by
 * `SettingsShell`: 1120×800 within 92% of the viewport width and 88% of its
 * height from `md` up, and a full-screen sheet below `md`, whose panes clear
 * the safe areas themselves so that their colors reach the screen's edges. It
 * does not scroll itself; its panes do. It has no built-in close button,
 * because the shell places one per layout.
 */
export function SettingsDialogContent({
  children,
  ...props
}: Omit<ComponentProps<typeof DialogPrimitive.Content>, "className">) {
  return (
    <DialogScrim
      className="
        animate-fade-in overflow-hidden bg-overlay
        md:edge-bottom md:p-4
        motion-safe:state-closed:animate-fade-out
      "
    >
      <Panel
        data-variant="settings"
        className="
          relative z-modal app-viewport flex w-full min-w-0 animate-fade-in
          flex-col overflow-hidden bg-background text-foreground
          md:m-auto md:settings-window md:animate-dialog-in md:rounded-2xl
          md:shadow-md
          md:motion-safe:state-closed:animate-dialog-out
        "
        {...props}
      >
        {children}
      </Panel>
    </DialogScrim>
  );
}

/**
 * The title and description, clear of the close button. On a phone only the
 * first of them, the title, is beside it; the rest takes the whole width.
 */
export function DialogHeader({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="dialog-header"
      className={cn(
        `
          flex flex-col gap-1
          max-sm:*:first:pr-10
          sm:pr-10
        `,
        className,
      )}
      {...props}
    />
  );
}

export function DialogFooter({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="dialog-footer"
      className={cn(
        `
          flex flex-col-reverse gap-2
          sm:flex-row sm:justify-end
        `,
        className,
      )}
      {...props}
    />
  );
}

export function DialogTitle({
  className,
  ...props
}: ComponentProps<typeof DialogPrimitive.Title>) {
  return (
    <DialogPrimitive.Title
      data-slot="dialog-title"
      className={cn(
        "text-lg leading-tight font-semibold tracking-tight",
        className,
      )}
      {...props}
    />
  );
}

export function DialogDescription({
  className,
  ...props
}: ComponentProps<typeof DialogPrimitive.Description>) {
  return (
    <DialogPrimitive.Description
      data-slot="dialog-description"
      className={cn("text-sm text-muted-foreground", className)}
      {...props}
    />
  );
}
