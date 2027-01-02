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
  RefObject,
} from "react";
import { flushSync } from "react-dom";

import { t } from "../i18n";
import { Button, type ButtonProps } from "./button";
import { cn } from "./cn";
import { Hold } from "./hold";
import { useStay, type Stay } from "./leave";
import { usePhoneLayout } from "./settings-shell";
import { useEdgeBack } from "./useEdgeBack";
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
  /** Closes it as Close does: with unsaved changes it asks first. */
  readonly close: () => void;
  /** Closes it without asking. */
  readonly discard: () => void;
  /** Says that a part of it has unsaved changes, until what it returns runs. */
  readonly keep: () => () => void;
  /** For going elsewhere while it is open; see `useStay`. */
  readonly stay: Omit<Stay, "covers">;
  /** Asks whether to discard the changes. */
  readonly asking: boolean;
  readonly answer: (discard: boolean) => void;
  /** What had the focus when it asked. */
  readonly askedFrom: RefObject<Element | null>;
}

/** The nearest dialog, or detail page, around. */
export const DialogContext = createContext<DialogState>({
  open: true,
  leaving: false,
  instant: false,
  onPresent: () => undefined,
  close: () => undefined,
  discard: () => undefined,
  keep: () => () => undefined,
  stay: {
    unsaved: () => false,
    leave: (go) => {
      go();
    },
    release: () => undefined,
  },
  asking: false,
  answer: () => undefined,
  askedFrom: { current: null },
});

/** Tells a `DialogExit` when the layer of the dialog right in it is gone. */
export const ExitContext = createContext<DialogState["onPresent"] | null>(null);

/**
 * Whether the dialog around is on its way out. What it shows is then its
 * last look: whatever follows something outside, such as the address, must
 * hold still until it is gone.
 */
export function useDialogLeaving(): boolean {
  return useContext(DialogContext).leaving;
}

/**
 * While `unsaved`, closing the dialog around by Close, Escape, a press
 * outside, or a swipe asks first whether to discard the changes. For a form
 * inside the dialog that keeps its own state; otherwise pass `dirty`.
 */
export function useUnsaved(unsaved: boolean): void {
  const { keep } = useContext(DialogContext);
  useLayoutEffect(() => (unsaved ? keep() : undefined), [unsaved, keep]);
}

/**
 * Asks before changes are lost: `leave` runs what loses them at once without
 * any, and otherwise once `answer` says so. `asking` while it waits for that.
 */
export function useDiscard() {
  const unsavedRef = useRef(0);
  const [asked, setAsked] = useState<{ readonly go: () => void } | null>(null);
  /** What had the focus when it asked. */
  const askedFrom = useRef<Element | null>(null);
  const keep = useCallback(() => {
    unsavedRef.current += 1;
    let kept = true;
    return () => {
      if (kept && unsavedRef.current > 0) unsavedRef.current -= 1;
      kept = false;
    };
  }, []);
  const release = useCallback(() => {
    unsavedRef.current = 0;
  }, []);
  const unsaved = useCallback(() => unsavedRef.current > 0, []);
  const leave = useCallback((go: () => void) => {
    if (unsavedRef.current > 0) {
      askedFrom.current = document.activeElement;
      setAsked({ go });
    } else go();
  }, []);
  const answer = useCallback(
    (discard: boolean) => {
      setAsked(null);
      if (discard && asked !== null) {
        release();
        asked.go();
      }
    },
    [asked, release],
  );
  const forget = useCallback(() => {
    setAsked(null);
  }, []);
  return {
    keep,
    release,
    unsaved,
    leave,
    answer,
    forget,
    askedFrom,
    asking: asked !== null,
  };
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
 * `DialogContent` is open.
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
  const { keep, release, unsaved, leave, answer, forget, asking, askedFrom } =
    useDiscard();
  if (asking && !open) forget();
  const change = useRef<(next: boolean) => void>(() => undefined);
  useLayoutEffect(() => {
    change.current = (next) => {
      setOwn(next);
      onOpenChange?.(next);
    };
  });
  const discard = useCallback(() => {
    change.current(false);
  }, []);
  const close = useCallback(() => {
    leave(discard);
  }, [leave, discard]);
  const stay = useMemo(
    () => ({
      unsaved,
      release,
      leave: (go: () => void) => {
        leave(() => {
          discard();
          go();
        });
      },
    }),
    [unsaved, release, leave, discard],
  );
  const state = useMemo(
    () => ({
      open,
      leaving: leaving || around,
      instant,
      onPresent,
      close,
      discard,
      keep,
      stay,
      asking: asking && open,
      answer,
      askedFrom,
    }),
    [
      open,
      leaving,
      around,
      instant,
      onPresent,
      close,
      discard,
      keep,
      stay,
      asking,
      answer,
      askedFrom,
    ],
  );
  return (
    <DialogPrimitive.Root
      data-slot="dialog"
      open={open}
      onOpenChange={(next) => {
        if (next) change.current(true);
        else close();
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
  size?: DialogSize;
  dismiss?: "free" | "buttons";
  /** Whether closing would lose what was changed in it. */
  dirty?: boolean;
  /** Accessible name of the built-in close button. */
  closeLabel?: string;
  closeDisabled?: boolean;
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
      // iOS sends a tap as a click only to what takes clicks, and Radix waits
      // for the click before it counts a tap outside the panel.
      onClick={() => undefined}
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

/** How a panel is laid out, for the parts of it. */
interface PanelState {
  readonly size: DialogSize | "page";
  /** On a phone, where buttons take the whole width. */
  readonly sheet: boolean;
  /** Has the built-in Close in its corner. */
  readonly closable: boolean;
}

/** A page of Settings sets it for the parts of a dialog shown in it. */
export const PanelContext = createContext<PanelState>({
  size: "form",
  sheet: false,
  closable: false,
});

const WIDTHS: Record<Exclude<DialogSize, "drawer">, string> = {
  confirm: "dialog-confirm-width",
  form: "dialog-form-width",
  wide: "dialog-wide-width",
};

/** Keep the portal, focus scope and form mounted when the layout changes. */
function DialogPanel({
  sheet,
  handle = true,
  stops,
  className,
  children,
  ...props
}: ComponentProps<typeof DialogPrimitive.Content> & {
  readonly sheet: boolean;
  /** Whether a swipe down may dismiss the sheet. */
  readonly handle?: boolean;
  readonly stops?: SheetStops | undefined;
}) {
  const busy = isBusy(props["aria-busy"]);
  return (
    <DialogScrim
      className={cn(
        sheet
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
      {sheet && (
        <SheetScrim
          className="
            motion-safe:group-state-closed/layer:animate-sheet-fade-out
          "
        />
      )}
      <Panel
        data-variant={sheet ? "bottom-sheet" : undefined}
        data-stop={
          stops === undefined ? undefined : stops.full ? "full" : "half"
        }
        className={cn(
          sheet
            ? `
              relative z-modal mt-auto flex max-h-full min-h-0 w-full shrink-0
              flex-col overflow-hidden rounded-t-2xl edge-right edge-bottom
              edge-left bg-surface-raised text-foreground
              motion-safe:animate-sheet-in motion-safe:transition-transform
              motion-safe:state-closed:animate-sheet-out
            `
            : `
              relative z-modal m-auto flex max-h-full min-h-0 min-w-0
              animate-dialog-in flex-col overflow-hidden rounded-2xl
              bg-surface-raised wrap-break-word text-foreground
              motion-safe:state-closed:animate-dialog-out
            `,
          stops !== undefined && "dialog-sheet-stops",
          className,
        )}
        {...props}
        onEscapeKeyDown={(event) => {
          if (busy) event.preventDefault();
          props.onEscapeKeyDown?.(event);
        }}
        onInteractOutside={(event) => {
          if (busy) event.preventDefault();
          props.onInteractOutside?.(event);
        }}
      >
        {sheet && handle && <SheetHandle stops={stops} />}
        {children}
        <DiscardQuestion />
      </Panel>
    </DialogScrim>
  );
}

function isBusy(busy: ComponentProps<"div">["aria-busy"]): boolean {
  return busy === true || busy === "true";
}

/**
 * Asked over a dialog with unsaved changes; see `useUnsaved`. Going on with
 * them returns the focus to where it was, unless `onCloseAutoFocus` does.
 */
export function DiscardQuestion({
  onCloseAutoFocus,
}: Pick<DialogContentProps, "onCloseAutoFocus">) {
  const { open, asking, answer, askedFrom } = useContext(DialogContext);
  return (
    <ConfirmDialog
      open={asking}
      onOpenChange={(open) => {
        if (!open) answer(false);
      }}
      title={t("ui.discard.title")}
      description={t("ui.discard.detail")}
      cancel={t("ui.discard.keep")}
      confirm={t("ui.discard.confirm")}
      destructive
      onConfirm={() => {
        answer(true);
      }}
      onCloseAutoFocus={
        onCloseAutoFocus ??
        ((event) => {
          event.preventDefault();
          const from = askedFrom.current;
          if (open && from instanceof HTMLElement) {
            from.focus({ preventScroll: true });
          }
        })
      }
    />
  );
}

/** The built-in Close. Its target is larger on touch, its look is not. */
function PanelClose({ label, disabled }: { label: string; disabled: boolean }) {
  const { size, sheet } = useContext(PanelContext);
  return (
    <DialogPrimitive.Close asChild>
      <Button
        variant="ghost"
        size="icon"
        aria-label={label}
        disabled={disabled}
        className={cn(
          "absolute",
          sheet && size !== "drawer"
            ? `
              top-6 right-4
              pointer-coarse:top-4 pointer-coarse:right-2
            `
            : `
              top-5 right-5
              pointer-coarse:top-3 pointer-coarse:right-3
            `,
        )}
      >
        <span
          className="
            flex h-8 w-8 items-center justify-center rounded-full bg-secondary
          "
        >
          <XIcon aria-hidden="true" className="size-4" />
        </span>
      </Button>
    </DialogPrimitive.Close>
  );
}

/**
 * A short question, a form or details, a page of text or tables, or a drawer
 * on the right for what may grow longer than the screen.
 */
export type DialogSize = "confirm" | "form" | "wide" | "drawer";

/**
 * The one dialog panel: centered, or on a phone a sheet from the bottom. A
 * `drawer` is as high as the window on the right, and covers a phone, where
 * Back closes it.
 * Give it a `DialogHeader` with a `DialogTitle` and a `DialogDescription`,
 * then a `DialogBody`, which alone scrolls, and a `DialogFooter`. A form
 * around the last two takes `className="contents"`.
 *
 * A press outside, Escape, Close and, on a sheet, a swipe down close it.
 * With `dirty` they ask first whether to discard the changes. While
 * `aria-busy` none of them does. With `dismiss="buttons"` a press outside and
 * a swipe never do, for what must not be lost to a slip, such as a secret.
 */
export function DialogContent({
  size = "form",
  dismiss = "free",
  dirty = false,
  closeLabel = t("common.close"),
  closeDisabled = false,
  className,
  children,
  ...props
}: DialogContentProps) {
  const sheet = usePhoneLayout();
  const closable = size !== "confirm";
  const state = useMemo(
    () => ({ size, sheet, closable }),
    [size, sheet, closable],
  );
  useUnsaved(dirty);
  if (size === "drawer") {
    return (
      <PanelContext value={state}>
        <DrawerPanel {...props} phone={sheet} dismiss={dismiss}>
          {children}
          <PanelClose
            label={closeLabel}
            disabled={closeDisabled || isBusy(props["aria-busy"])}
          />
        </DrawerPanel>
      </PanelContext>
    );
  }
  return (
    <PanelContext value={state}>
      <DialogPanel
        {...props}
        sheet={sheet}
        handle={dismiss === "free"}
        className={cn(
          // The focus may start on the panel, which is no control.
          "focus:outline-none",
          sheet ? "dialog-sheet-height wrap-break-word" : WIDTHS[size],
          sheet && dismiss !== "free" && "pt-5",
          className,
        )}
        onOpenAutoFocus={(event) => {
          props.onOpenAutoFocus?.(event);
          // A tap opens the sheet without summoning the software keyboard.
          if (
            sheet &&
            !event.defaultPrevented &&
            document.documentElement.hasAttribute("data-touch-focus") &&
            event.currentTarget instanceof HTMLElement
          ) {
            event.preventDefault();
            event.currentTarget.focus({ preventScroll: true });
          }
        }}
        onInteractOutside={(event) => {
          if (dismiss !== "free") event.preventDefault();
          props.onInteractOutside?.(event);
        }}
      >
        {children}
        {closable && (
          <PanelClose
            label={closeLabel}
            disabled={closeDisabled || isBusy(props["aria-busy"])}
          />
        )}
      </DialogPanel>
    </PanelContext>
  );
}

/** A drawer, which Back closes alone where it covers the screen. */
function DrawerPanel({
  ref,
  phone,
  dismiss,
  children,
  ...props
}: Omit<ComponentProps<typeof DialogPrimitive.Content>, "className"> & {
  readonly phone: boolean;
  readonly dismiss: "free" | "buttons";
}) {
  const { open } = useContext(DialogContext);
  const panel = useRef<HTMLDivElement>(null);
  useImperativeHandle<HTMLDivElement | null, HTMLDivElement | null>(
    ref,
    () => panel.current,
    [],
  );
  const busy = isBusy(props["aria-busy"]);
  return (
    <SideSheetContent
      {...props}
      ref={panel}
      onEscapeKeyDown={(event) => {
        if (busy) event.preventDefault();
        props.onEscapeKeyDown?.(event);
      }}
      onInteractOutside={(event) => {
        if (busy || dismiss !== "free") event.preventDefault();
        props.onInteractOutside?.(event);
      }}
    >
      {children}
      <DiscardQuestion />
      {open && !busy && (
        <DrawerBack panel={panel} phone={phone} swipes={dismiss === "free"} />
      )}
    </SideSheetContent>
  );
}

/** A finger has moved it off the screen already. */
function skipExit(panel: HTMLElement): void {
  panel.dataset["swiped"] = "";
}

/** Mounted in the drawer, so that its panel is there. */
function DrawerBack({
  panel,
  phone,
  swipes,
}: {
  readonly panel: RefObject<HTMLDivElement | null>;
  readonly phone: boolean;
  readonly swipes: boolean;
}) {
  const { stay, close, discard } = useContext(DialogContext);
  useStay({ ...stay, covers: () => phone }, true);
  useEdgeBack(panel, phone && swipes, () => {
    if (stay.unsaved()) {
      close();
      return;
    }
    if (panel.current !== null) skipExit(panel.current);
    flushSync(discard);
  });
  return null;
}

/**
 * A short question with its two answers. On a phone they stand under each
 * other, the one that does it first. `children` go between the text and the
 * buttons. While `busy` it stays open; `problem` says why it failed.
 */
export function ConfirmDialog({
  open,
  onOpenChange,
  trigger,
  title,
  description,
  problem = null,
  cancel = t("common.cancel"),
  confirm,
  destructive = false,
  busy = false,
  disabled = false,
  onConfirm,
  children,
  ...props
}: Omit<
  DialogContentProps,
  | "size"
  | "title"
  | "dirty"
  | "dismiss"
  | "closeLabel"
  | "closeDisabled"
  | "aria-busy"
> & {
  readonly open?: boolean | undefined;
  readonly onOpenChange?: ((open: boolean) => void) | undefined;
  /** The button that opens it. */
  readonly trigger?: ReactNode;
  readonly title: ReactNode;
  readonly description?: ReactNode;
  readonly problem?: ReactNode;
  readonly cancel?: ReactNode;
  readonly confirm: ReactNode;
  readonly destructive?: boolean;
  readonly busy?: boolean;
  /** Whether it can only be cancelled for now. */
  readonly disabled?: boolean;
  readonly onConfirm: () => void;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      {trigger === undefined ? null : (
        <DialogTrigger asChild>{trigger}</DialogTrigger>
      )}
      <DialogContent
        {...(description === undefined
          ? { "aria-describedby": undefined }
          : {})}
        {...props}
        size="confirm"
        aria-busy={busy || undefined}
      >
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          {description === undefined ? null : (
            <DialogDescription>{description}</DialogDescription>
          )}
        </DialogHeader>
        {children === undefined && problem === null ? null : (
          <DialogBody>
            {children}
            {problem === null ? null : (
              <p role="alert" className="text-sm text-destructive">
                {problem}
              </p>
            )}
          </DialogBody>
        )}
        <DialogFooter>
          <DialogCancel disabled={busy}>{cancel}</DialogCancel>
          <Button
            variant={destructive ? "destructive" : "default"}
            disabled={busy || disabled}
            onClick={onConfirm}
          >
            {confirm}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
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
 * A sheet from the bottom at any width, for what has its own wide form; use
 * `DialogContent` otherwise. The caller places `scroll-bottom` on the final
 * scroller or `safe-bottom` below fixed actions. The sheet's surface runs on
 * behind the keyboard, whose corners may be round; its content ends above. A
 * height set on it includes that part. With `stops` it has two heights.
 */
export function BottomSheetContent(
  props: ComponentProps<typeof DialogPrimitive.Content> & {
    readonly stops?: SheetStops | undefined;
  },
) {
  return <DialogPanel sheet {...props} />;
}

/**
 * For a sheet that first takes about half of the screen and the whole of it
 * once it is pulled up by its handle, or by what carries `data-sheet-grip`. A
 * swipe down leads back to half before it closes the sheet. Its height is then
 * its own, whatever it shows.
 */
export interface SheetStops {
  readonly full: boolean;
  readonly onFull: (full: boolean) => void;
}

/** A swipe closes the sheet from this many pixels on. */
const PULLED = 56;
/** Or from these on, if it was this fast in px/ms as the finger left. */
const FLICKED = 16;
const FLICK_SPEED = 0.5;

interface Pull {
  /** Of the pointer that holds it; null for a finger on the panel. */
  readonly pointerId: number | null;
  readonly startY: number;
  /** Where the sheet was. */
  readonly offset: number;
  /** How high it was. */
  readonly height: number;
  /** The last moves, for the speed. */
  readonly trail: { readonly y: number; readonly at: number }[];
}

/** Whether something between `target` and `panel` scrolls up from here. */
function scrolled(target: Element, panel: HTMLElement): boolean {
  for (
    let element: Element | null = target;
    element !== null;
    element = element === panel ? null : element.parentElement
  ) {
    if (element.scrollTop > 0) return true;
  }
  return false;
}

/** Whether a finger on `target` means that control, not the sheet. */
function takesPull(target: Element, panel: HTMLElement): boolean {
  if (
    target === document.activeElement &&
    target.matches("input, textarea, [contenteditable]")
  ) {
    return true;
  }
  if (target.closest('input[type="range"], [role="slider"]') !== null) {
    return true;
  }
  for (
    let element: Element | null = target;
    element !== null && element !== panel;
    element = element.parentElement
  ) {
    if (getComputedStyle(element).touchAction === "none") return true;
  }
  return false;
}

/**
 * The handle of a sheet, and the swipe down that closes the sheet. A finger
 * may start it anywhere: in what scrolls once that is at its top. A mouse has
 * the handle only.
 */
function SheetHandle({ stops }: { readonly stops: SheetStops | undefined }) {
  const { close } = useContext(DialogContext);
  const held = useRef<Pull | null>(null);

  const grab = (
    panel: HTMLElement,
    pointerId: number | null,
    y: number,
    at: number,
  ) => {
    // Catch a returning sheet where it is. Its translate is only ever vertical
    // and in pixels; the entrance animation uses transform independently.
    const translate = getComputedStyle(panel).getPropertyValue("translate");
    held.current = {
      pointerId,
      startY: y,
      offset: Number.parseFloat(translate.split(" ")[1] ?? "0") || 0,
      height: panel.offsetHeight,
      trail: [{ y, at }],
    };
    panel.style.setProperty("transition", "none");
    panel.style.setProperty("translate", translate);
  };

  const move = (panel: HTMLElement, pull: Pull, y: number, at: number) => {
    pull.trail.push({ y, at });
    while (pull.trail.length > 2 && at - (pull.trail[0]?.at ?? at) > 100) {
      pull.trail.shift();
    }
    const by = pull.offset + y - pull.startY;
    panel.style.setProperty("translate", `0 ${String(Math.max(0, by))}px`);
    if (stops !== undefined && !stops.full) {
      // Pulled up it grows, as far as the sheet may (`max-height`).
      const height = pull.height - Math.min(0, by);
      panel.style.setProperty("height", `${String(height)}px`);
    }
  };

  /** Lets go at `y`, or returns to rest if that is null. */
  const drop = (
    panel: HTMLElement,
    pull: Pull,
    y: number | null,
    at: number,
  ) => {
    held.current = null;
    // Closed meanwhile, such as with Escape: it leaves from where it is held.
    if (panel.dataset["state"] === "closed") return;
    const first = pull.trail[0];
    const elapsed = first === undefined ? 0 : Math.max(1, at - first.at);
    const speed =
      first === undefined || y === null ? 0 : (y - first.y) / elapsed;
    const settle = () => {
      panel.style.removeProperty("transition");
      panel.style.removeProperty("translate");
      panel.style.removeProperty("height");
    };
    if (
      stops !== undefined &&
      !stops.full &&
      y !== null &&
      (pull.startY - y >= PULLED ||
        (pull.startY - y >= FLICKED && -speed >= FLICK_SPEED))
    ) {
      settle();
      stops.onFull(true);
      return;
    }
    const dismissed =
      y !== null &&
      (y - pull.startY >= PULLED ||
        (y - pull.startY >= FLICKED && speed >= FLICK_SPEED)) &&
      panel.getAttribute("aria-busy") !== "true";
    if (!dismissed) {
      settle();
      return;
    }
    // All the way down in one go still closes it.
    if (stops?.full === true && y - pull.startY < pull.height / 2) {
      settle();
      stops.onFull(false);
      return;
    }
    // Let go where the finger did. The exit starts there (`markLeave`), also
    // when the caller closes a moment later, as by going back in history.
    // Where it declines, the sheet returns to rest after this wait.
    getComputedStyle(panel).getPropertyValue("translate");
    panel.style.removeProperty("transition");
    panel.style.setProperty("transition-delay", "100ms");
    panel.style.removeProperty("translate");
    close();
  };

  const pulls = useRef({ grab, move, drop });
  useLayoutEffect(() => {
    pulls.current = { grab, move, drop };
  });

  // React's own touchmove listener is passive, but only canceling the moves
  // keeps the browser from scrolling or, on the handle, from taking a flung
  // swipe as a fling, which the next tap would only stop, without a click.
  const attach = useCallback((handle: HTMLDivElement) => {
    const panel = handle.parentElement;
    if (panel === null) return;
    let start: { x: number; y: number; at: number } | null = null;
    const onStart = (event: TouchEvent) => {
      const { target } = event;
      const finger = event.touches[0];
      const mine = held.current?.pointerId === null;
      if (mine && held.current !== null) {
        pulls.current.drop(panel, held.current, null, event.timeStamp);
      }
      start =
        finger !== undefined &&
        event.touches.length === 1 &&
        target instanceof Element &&
        !handle.contains(target) &&
        panel.getAttribute("aria-busy") !== "true" &&
        !takesPull(target, panel)
          ? { x: finger.clientX, y: finger.clientY, at: event.timeStamp }
          : null;
    };
    const onMove = (event: TouchEvent) => {
      const finger = event.touches[0];
      const { target } = event;
      if (finger === undefined || event.touches.length !== 1) return;
      if (start !== null && target instanceof Element) {
        const down = finger.clientY - start.y;
        const across = Math.abs(finger.clientX - start.x);
        if (down === 0 && across === 0) return;
        const grip =
          panel.dataset["stop"] === "half" &&
          target.closest("[data-sheet-grip]") !== null;
        if (
          (down > across || (grip && -down > across)) &&
          event.cancelable &&
          held.current === null &&
          (grip || !scrolled(target, panel))
        ) {
          pulls.current.grab(panel, null, start.y, start.at);
        }
        start = null;
      }
      const pull = held.current;
      if (pull === null) return;
      if (event.cancelable) event.preventDefault();
      if (pull.pointerId === null) {
        pulls.current.move(panel, pull, finger.clientY, event.timeStamp);
      }
    };
    const onEnd = (event: TouchEvent) => {
      start = null;
      const pull = held.current;
      if (pull?.pointerId !== null) return;
      const y =
        event.type === "touchend"
          ? (event.changedTouches[0]?.clientY ?? null)
          : null;
      // What was under the finger was not tapped.
      if (y !== null && y !== pull.startY && event.cancelable) {
        event.preventDefault();
      }
      pulls.current.drop(panel, pull, y, event.timeStamp);
    };
    panel.addEventListener("touchstart", onStart, { passive: true });
    panel.addEventListener("touchmove", onMove, { passive: false });
    panel.addEventListener("touchend", onEnd);
    panel.addEventListener("touchcancel", onEnd);
    return () => {
      panel.removeEventListener("touchstart", onStart);
      panel.removeEventListener("touchmove", onMove);
      panel.removeEventListener("touchend", onEnd);
      panel.removeEventListener("touchcancel", onEnd);
      // A resize can remove the handle mid-swipe but leave the panel open.
      if (held.current) {
        panel.style.removeProperty("transition");
        panel.style.removeProperty("translate");
        panel.style.removeProperty("height");
        held.current = null;
      }
    };
  }, []);

  const release = (event: PointerEvent<HTMLDivElement>) => {
    const panel = event.currentTarget.parentElement;
    const pull = held.current;
    if (!panel || pull?.pointerId !== event.pointerId) return;
    drop(
      panel,
      pull,
      event.type === "pointerup" ? event.clientY : null,
      event.timeStamp,
    );
  };

  return (
    <div
      ref={attach}
      aria-hidden="true"
      className="
        flex h-5 w-full shrink-0 touch-none items-center justify-center
      "
      onPointerDown={(event) => {
        const panel = event.currentTarget.parentElement;
        if (
          !panel ||
          event.button !== 0 ||
          !event.isPrimary ||
          held.current ||
          panel.getAttribute("aria-busy") === "true"
        ) {
          return;
        }
        event.currentTarget.setPointerCapture(event.pointerId);
        grab(panel, event.pointerId, event.clientY, event.timeStamp);
      }}
      onPointerMove={(event) => {
        const panel = event.currentTarget.parentElement;
        const pull = held.current;
        if (!panel || pull?.pointerId !== event.pointerId) return;
        move(panel, pull, event.clientY, event.timeStamp);
      }}
      onPointerUp={release}
      onPointerCancel={release}
      onLostPointerCapture={release}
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
  /** Below the picture, such as a button about it; it takes its own room. */
  footer?: ReactNode;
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
  footer,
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
        absolute inset-0 z-modal flex flex-col text-monitor-foreground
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
      <div className="relative min-h-0 flex-1">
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
              className={cn(footer === undefined ? "image-fit" : "image-above")}
            />
          )}
        </div>
        <div
          className="
            pointer-events-none absolute inset-0 flex items-center
            justify-center edge-top edge-right edge-left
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
      </div>
      {footer === undefined ? null : (
        <div
          className="
            edge-right edge-left bg-surface-raised px-4 pt-4 safe-bottom
            text-foreground
          "
        >
          {footer}
        </div>
      )}
    </Panel>
  );
}

/**
 * The title and description, which stay above what scrolls. `action` is an
 * icon button right before Close.
 */
export function DialogHeader({
  action,
  className,
  children,
  ...props
}: ComponentProps<"div"> & { readonly action?: ReactNode }) {
  const { size, sheet, closable } = useContext(PanelContext);
  return (
    <div
      data-slot="dialog-header"
      className={cn(
        "flex shrink-0 items-start gap-2",
        size === "drawer"
          ? cn("pt-5 pb-4", sheet ? "px-5" : "px-6")
          : sheet
            ? "pt-1 pr-4 pb-3 pl-5"
            : cn("px-6 pt-5 pb-4", size === "confirm" && "pt-6 pb-5"),
      )}
      {...props}
    >
      <div
        className={cn(
          "flex min-w-0 flex-1 flex-col gap-1 wrap-anywhere",
          className,
        )}
      >
        {children}
      </div>
      {action === undefined || action === null ? null : (
        <div
          className="
            flex shrink-0
            pointer-coarse:-my-2
          "
        >
          {action}
        </div>
      )}
      {closable && <div aria-hidden="true" className="w-8 shrink-0" />}
    </div>
  );
}

/** The part between header and footer, which scrolls when it is too tall. */
export function DialogBody({
  className,
  children,
  ...props
}: ComponentProps<"div">) {
  const { size, sheet } = useContext(PanelContext);
  if (size === "page") {
    return (
      <div
        data-slot="dialog-body"
        className={cn("flex min-w-0 flex-col gap-4", className)}
        {...props}
      >
        {children}
      </div>
    );
  }
  return (
    <div
      data-slot="dialog-body"
      className={cn(
        `
          min-h-0 min-w-0 scroll-py-2 overflow-y-auto overscroll-contain
          last-of-type:scroll-bottom
        `,
        size === "drawer" && "flex-1",
      )}
      {...props}
    >
      {/* Not the scroller itself, whose children would shrink to fit. */}
      <div
        className={cn(
          "flex min-w-0 flex-col gap-4 pt-1 pb-5",
          // What takes the rest of a drawer can grow into it.
          size === "drawer" && "min-h-full",
          sheet ? "px-5" : "px-6",
          className,
        )}
      >
        {children}
      </div>
    </div>
  );
}

/**
 * The buttons, always in sight, the main one last. On a phone they take the
 * whole width, the main one first and above the others.
 */
export function DialogFooter({ className, ...props }: ComponentProps<"div">) {
  const { size, sheet } = useContext(PanelContext);
  if (size === "page") {
    // Over the end of the page while that is further down.
    return (
      <div
        data-slot="dialog-footer"
        className={cn(
          `
            sticky bottom-0 z-sticky flex min-w-0 flex-wrap items-center
            justify-end gap-2 rounded-2xl bg-popover py-2 pr-2 pl-4 shadow-md
            md:-bottom-6
          `,
          className,
        )}
        {...props}
      />
    );
  }
  return (
    <div
      data-slot="dialog-footer"
      className={cn(
        "shrink-0",
        sheet
          ? `
            flex flex-col-reverse gap-2 px-5 pt-3 safe-bottom
            *:h-12 *:rounded-xl *:text-lg
          `
          : "flex flex-wrap items-center justify-end gap-2 px-6 py-4",
        size === "confirm"
          ? cn(!sheet && "pt-0 pb-6")
          : "border-t border-border",
        className,
      )}
      {...props}
    />
  );
}

/**
 * Closes the dialog without asking about unsaved changes. A sheet other than
 * a question goes without it, since Close is in its corner.
 */
export function DialogCancel({
  children = t("common.cancel"),
  onClick,
  ...props
}: Omit<ButtonProps, "variant" | "size">) {
  const { size, sheet } = useContext(PanelContext);
  const { discard } = useContext(DialogContext);
  if (sheet && size !== "confirm") return null;
  return (
    <Button
      variant="secondary"
      onClick={(event) => {
        onClick?.(event);
        if (!event.defaultPrevented) discard();
      }}
      {...props}
    >
      {children}
    </Button>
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
        "text-xl leading-snug font-semibold tracking-tight",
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
