import {
  ArrowLeft,
  ArrowRight,
  Hand,
  Keyboard,
  LogOut,
  Plus,
  RotateCw,
  X,
} from "lucide-react";
import {
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  type SubmitEvent,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";

import { apple, Button, cn, Input, Textarea } from "../../ui";
import { useLocalAction } from "../chat/manageLocal";
import type { Bot } from "../connection";
import { MonitorFrame } from "../screen/Monitor";
import { ViewerContent, type ViewerProps } from "../screen/ViewerFrame";
import { BlankStart } from "./BlankStart";
import {
  type BrowserAction,
  MAX_ADDRESS,
  nextZoom,
  pageKey,
  pagePoint,
  pictureScale,
  pictureZoom,
  typedParts,
  webAddress,
  zoomKey,
  type ZoomStep,
} from "./input";
import {
  type BrowserPage,
  type BrowserSession,
  type BrowserState,
  CONNECTING,
  openBrowser,
} from "./session";

/** How far a press may wander and still be a click, in CSS pixels. */
const CLICK_SLOP = 8;
/** Page pixels of one wheel line, for wheels that count in lines. */
const WHEEL_LINE = 16;
/** How long the zoom just chosen is shown. */
const ZOOM_SHOWN_MS = 1500;

/** The address of an empty tab, and of a popup its opener writes into. */
const BLANK_URL = "about:blank";
/** Rows of a picture read back at a time to look for anything on it. */
const STRIP = 128;
/** One pixel of opaque white, as `getImageData` gives it. */
const WHITE = 0xffffffff;

/** Edits of the hidden field that stand for a key, by `inputType`. */
const EDIT_KEYS: Readonly<Record<string, string>> = {
  deleteContentBackward: "Backspace",
  deleteContentForward: "Delete",
  insertLineBreak: "Enter",
  insertParagraph: "Enter",
};

/** A press on the picture that has not ended. */
interface Press {
  readonly id: number;
  readonly startX: number;
  readonly startY: number;
  readonly touch: boolean;
  /** A right click, or a click with Control on a Mac. */
  readonly secondary: boolean;
  /** It began on the start screen, so it is not meant for any page. */
  readonly blank: boolean;
  /** Where a touch last scrolled to. */
  y: number;
  moved: boolean;
}

/** Draws `picture` at its own size, one canvas pixel per page pixel. */
async function drawPicture(canvas: HTMLCanvasElement | null, picture: Blob) {
  const bitmap = await createImageBitmap(picture);
  try {
    const context = canvas?.getContext("2d");
    if (canvas === null || context === null || context === undefined) {
      throw new Error("no canvas");
    }
    if (canvas.width !== bitmap.width || canvas.height !== bitmap.height) {
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
    }
    context.drawImage(bitmap, 0, 0);
  } finally {
    bitmap.close();
  }
}

/** Whether nothing at all is on `canvas`, which holds the picture drawn. */
function isWhite(canvas: HTMLCanvasElement): boolean {
  const context = canvas.getContext("2d");
  if (context === null) {
    return false;
  }
  const { width, height } = canvas;
  for (let top = 0; top < height; top += STRIP) {
    const rows = Math.min(STRIP, height - top);
    const { data } = context.getImageData(0, top, width, rows);
    if (!new Uint32Array(data.buffer).every((pixel) => pixel === WHITE)) {
      return false;
    }
  }
  return true;
}

/**
 * Draws the pictures of one connection on the canvas of `target` and tells
 * `onBlank` for each whether it is an empty tab: `about:blank` with nothing on
 * it. The pixels are read back only for that address, and only when the
 * picture is not byte for byte the last one looked at. A null picture means
 * that the one drawn is now of the page given.
 */
function painter(
  target: RefObject<HTMLCanvasElement | null>,
  onBlank: (blank: boolean) => void,
) {
  let seen: { readonly bytes: Uint8Array; readonly blank: boolean } | null =
    null;
  let covered = false;
  return async (picture: Blob | null, { url }: BrowserPage) => {
    // Before it is drawn, so that an empty page never shows in between.
    const empty = url === BLANK_URL;
    const bytes =
      empty && picture !== null
        ? new Uint8Array(await picture.arrayBuffer())
        : null;
    const canvas = target.current;
    if (picture !== null) {
      await drawPicture(canvas, picture);
    }
    if (!empty || canvas === null) {
      covered = false;
      onBlank(false);
      return;
    }
    let blank: boolean;
    if (bytes === null) {
      blank = isWhite(canvas);
    } else {
      if (
        seen?.bytes.length !== bytes.length ||
        !seen.bytes.every((byte, index) => byte === bytes[index])
      ) {
        seen = { bytes, blank: isWhite(canvas) };
      }
      ({ blank } = seen);
    }
    if (blank && !covered) {
      // Within the task that drew it, or the white picture may be painted
      // before the start screen covers it.
      flushSync(() => {
        onBlank(true);
      });
    } else {
      onBlank(blank);
    }
    covered = blank;
  };
}

function frameStatus({ phase, page }: BrowserState) {
  switch (phase) {
    case "connecting":
      return { label: "Connecting", tone: "pending" } as const;
    case "live":
      return page === null
        ? ({ label: "Starting browser", tone: "pending" } as const)
        : ({ label: "Live", tone: "live" } as const);
    case "failed":
      return { label: "Disconnected", tone: "failed" } as const;
  }
}

function controlLabel({ control, settling }: BrowserState): string {
  switch (control) {
    case "none":
      return "View only";
    case "taking":
      return "Waiting for the bot";
    case "held":
      return settling ? "Waiting for the page" : "You have control";
    case "returning":
      return "Returning control";
  }
}

/**
 * One connection to the browser of `bot`, the default one or, with a
 * `nodeId`, the one on that node, shown in the shell of the Screen panel.
 * It is view only until the user takes control in the large view; the bot
 * cannot use the browser meanwhile. Leaving the large view gives control
 * back, or takes back the request for it. Unmounting ends the connection. A
 * lost one is not resumed by itself. The parent remounts it (through `key`)
 * for a new session, bot, or browser, and takes it away once the engine ended
 * it because nobody used the browser (`onIdle`). `onUse` hears of all that the
 * engine counts as use: opening it, control, and input.
 *
 * An empty tab shows a start screen instead. Its page gets no input: there,
 * the address is what the user can enter something in.
 */
export function BrowserViewer({
  bot,
  nodeId,
  title,
  deviceKey,
  expanded,
  onRetry,
  onIdle,
  onUse,
}: ViewerProps & {
  readonly bot: Bot;
  /** Null for the default browser. */
  readonly nodeId: number | null;
  readonly onIdle: () => void;
  readonly onUse?: () => void;
}) {
  const botId = bot.id;
  const hintId = useId();
  const errorId = useId();
  const canvas = useRef<HTMLCanvasElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const address = useRef<HTMLInputElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const session = useRef<BrowserSession | null>(null);
  const press = useRef<Press | null>(null);
  const composing = useRef(false);
  /** When a composition last ended, in event time. */
  const composedAt = useRef(-1);
  const wasHeld = useRef(false);
  /** Fraction of a page pixel still to scroll. */
  const scrollRest = useRef(0);
  /** The zoom asked for, until a picture of the page shows what it has. */
  const askedZoom = useRef<number | null>(null);
  /** Shift+Esc gave control back and may still be held down. */
  const escaped = useRef(false);
  const [state, setState] = useState(CONNECTING);
  /** The picture drawn last is of an empty tab. */
  const [blank, setBlank] = useState(false);
  /** Text of an input method still being composed. */
  const [preedit, setPreedit] = useState("");
  /** The zoom just chosen; a new object for each press, also at the end. */
  const [zoomed, setZoomed] = useState<{ readonly percent: number } | null>(
    null,
  );
  /** The address being entered; null shows the page's own. */
  const [draft, setDraft] = useState<string | null>(null);
  const [forNewTab, setForNewTab] = useState(false);
  const [refused, setRefused] = useState(false);
  /**
   * The last input outside the hidden field was a key, not a press: then the
   * picture shows that the field has the focus. The field cannot tell by
   * itself, as `:focus-visible` always matches a text field.
   */
  const [keyed, setKeyed] = useState(false);

  const { phase, control, page, settling, notice } = state;
  // Control never follows into the small view, not even until the session,
  // which an effect below tells, has given it back.
  const held = expanded && control === "held";
  const wanted = held || (expanded && control === "taking");
  const failed = phase === "failed";
  const activeTab = page?.tabs.find((tab) => tab.active);
  const severalTabs = page !== null && page.tabs.length > 1;

  // What was being entered ends with the control, however that ended.
  if (
    !held &&
    (draft !== null || forNewTab || refused || preedit !== "" || zoomed)
  ) {
    setZoomed(null);
    setDraft(null);
    setForNewTab(false);
    setRefused(false);
    setPreedit("");
  }

  const onEnded = useEffectEvent(onIdle);
  const onUsed = useEffectEvent(() => onUse?.());
  useEffect(() => {
    const opened = openBrowser({
      nodeId,
      botId: BigInt(botId),
      deviceKey,
      draw: painter(canvas, setBlank),
      onState: setState,
      onIdle: () => {
        onEnded();
      },
      onUse: () => {
        onUsed();
      },
    });
    session.current = opened;
    return () => {
      opened.close();
      session.current = null;
    };
  }, [nodeId, botId, deviceKey]);

  useEffect(() => {
    if (!expanded) {
      session.current?.setControl(false);
    }
  }, [expanded]);

  useEffect(() => {
    if (!settling) {
      askedZoom.current = null;
    }
  }, [settling]);

  useEffect(() => {
    if (zoomed === null) {
      return;
    }
    const timer = window.setTimeout(() => {
      setZoomed(null);
    }, ZOOM_SHOWN_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [zoomed]);

  const focusEntry = () => {
    (blank ? address : field).current?.focus({ preventScroll: true });
  };
  const onHeld = useEffectEvent(focusEntry);

  useEffect(() => {
    const input = field.current;
    const focused = document.activeElement;
    const unfocused = focused === null || focused === document.body;
    if (held) {
      onHeld();
    } else if (wasHeld.current) {
      composing.current = false;
      press.current = null;
      scrollRest.current = 0;
      if (input !== null) {
        input.value = "";
      }
      // The field may have left with the focus, as a phone's address does on
      // an empty tab; the button takes it.
      if (unfocused || focused === input || focused === address.current) {
        toggle.current?.focus({ preventScroll: true });
      }
    }
    wasHeld.current = held;
  }, [held]);

  const act = (action: BrowserAction, repeat = false) =>
    held && (session.current?.act(action, repeat) ?? false);

  /** Input for the page itself, which an empty tab does not get. */
  const actOnPage = (action: BrowserAction, repeat = false) =>
    !blank && act(action, repeat);

  /** Sends the text in the hidden field and empties it. */
  const flush = () => {
    const input = field.current;
    if (input === null || input.value === "") {
      return;
    }
    const { value } = input;
    input.value = "";
    for (const text of typedParts(value)) {
      if (!actOnPage({ type: "type", text })) {
        return;
      }
    }
  };

  /** Ends a composition, so its text goes ahead of what comes next. */
  const commit = () => {
    if (composing.current) {
      field.current?.blur();
    }
  };

  /** Changes the page's zoom, from the one its picture shows. */
  const zoom = (step: ZoomStep) => {
    const from = askedZoom.current ?? pictureZoom(canvas.current?.width ?? 0);
    const percent = nextZoom(from, step);
    if (percent !== from) {
      if (composing.current) {
        commit();
        field.current?.focus({ preventScroll: true });
      }
      if (!actOnPage({ type: "zoom", percent })) {
        return;
      }
      askedZoom.current = percent;
    }
    setZoomed({ percent });
  };

  const scroll = (cssPixels: number) => {
    const element = canvas.current;
    if (element === null) {
      return;
    }
    const scale = pictureScale(element.getBoundingClientRect(), element);
    if (!(scale > 0)) {
      return;
    }
    const total = scrollRest.current + cssPixels / scale;
    const delta = Math.trunc(total);
    scrollRest.current = total - delta;
    if (delta !== 0) {
      actOnPage({ type: "scroll", delta });
    }
  };

  const giveBack = () => {
    session.current?.setControl(false);
    toggle.current?.focus({ preventScroll: true });
  };

  const toggleControl = () => {
    // Safari does not focus a pressed button; the hidden field takes the
    // focus from it once control is granted.
    toggle.current?.focus({ preventScroll: true });
    if (wanted) {
      giveBack();
    } else {
      session.current?.setControl(true);
    }
  };

  // Only a press of the user's own takes control.
  useLocalAction("offer_takeover", () => {
    if (phase !== "live" || wanted) {
      throw new Error("There is no browser to take control of now.");
    }
    if (!expanded) {
      throw new Error(
        "Control is only in the large view. Make the screen large first.",
      );
    }
    toggle.current?.focus({ preventScroll: true });
  });
  useLocalAction("return_control", () => {
    if (!wanted) {
      throw new Error("You do not have control of a browser.");
    }
    giveBack();
  });

  const stopEntering = () => {
    setDraft(null);
    setForNewTab(false);
    setRefused(false);
  };

  // Before the document's own listeners: Escape would minimize the view,
  // which ends the control instead of reaching the page.
  const onEscape = useEffectEvent((event: KeyboardEvent) => {
    if (event.key !== "Escape") {
      return;
    }
    if (!wanted) {
      escaped.current &&= event.repeat;
      if (escaped.current) {
        event.preventDefault();
        event.stopPropagation();
      }
      return;
    }
    const onPage = event.target === field.current;
    event.stopPropagation();
    if (event.shiftKey) {
      event.preventDefault();
      escaped.current = true;
      giveBack();
    } else if (event.isComposing) {
      return;
    } else if (onPage) {
      event.preventDefault();
      actOnPage({ type: "press", key: "Escape" }, event.repeat);
    } else {
      event.preventDefault();
      stopEntering();
    }
  });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.target !== field.current) {
        setKeyed(true);
      }
      onEscape(event);
    };
    const onPress = () => {
      setKeyed(false);
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointerdown", onPress, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointerdown", onPress, true);
    };
  }, []);

  // A phone keyboard edits without naming the key. The field is empty then,
  // so nothing would change in it; React has no event for this.
  const onEdit = useEffectEvent((event: InputEvent) => {
    const key = EDIT_KEYS[event.inputType];
    if (key !== undefined && !event.isComposing && !composing.current) {
      event.preventDefault();
      actOnPage({ type: "press", key });
    }
  });
  // React listens for the wheel passively, which cannot keep the page around
  // from scrolling along.
  const onWheel = useEffectEvent((event: WheelEvent) => {
    event.preventDefault();
    const unit =
      event.deltaMode === WheelEvent.DOM_DELTA_LINE
        ? WHEEL_LINE
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
          ? (canvas.current?.clientHeight ?? 0)
          : 1;
    // A pinch on a trackpad is no scrolling.
    if (!event.ctrlKey) {
      scroll(event.deltaY * unit);
    }
  });
  useEffect(() => {
    const input = field.current;
    const surface = canvas.current;
    if (!held || input === null || surface === null) {
      return;
    }
    const edit = (event: InputEvent) => {
      onEdit(event);
    };
    const wheel = (event: WheelEvent) => {
      onWheel(event);
    };
    input.addEventListener("beforeinput", edit);
    surface.addEventListener("wheel", wheel, { passive: false });
    return () => {
      input.removeEventListener("beforeinput", edit);
      surface.removeEventListener("wheel", wheel);
    };
  }, [held]);

  const onPointerUp = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const started = press.current;
    if (started?.id !== event.pointerId) {
      return;
    }
    press.current = null;
    if (!held || started.moved) {
      return;
    }
    if (started.blank) {
      address.current?.focus({ preventScroll: true });
      return;
    }
    const element = event.currentTarget;
    const point = pagePoint(
      element.getBoundingClientRect(),
      element,
      started.startX,
      started.startY,
    );
    if (point !== null) {
      commit();
      actOnPage(
        started.secondary
          ? { type: "pointer", ...point, button: "right" }
          : { type: "pointer", ...point },
      );
    }
    // On touch this would raise the keyboard on every tap.
    if (!started.touch) {
      field.current?.focus({ preventScroll: true });
    }
  };

  const onSubmit = (event: SubmitEvent) => {
    event.preventDefault();
    if (draft === null) {
      // The engine may have cut a long address short, so it is not sent back.
      act({ type: "reload" });
      return;
    }
    const url = webAddress(draft);
    if (url === null) {
      setRefused(true);
      return;
    }
    if (act({ type: forNewTab ? "new_tab" : "open", url })) {
      stopEntering();
      field.current?.focus({ preventScroll: true });
    }
  };

  // Two floating groups, each only as large as it needs: the tabs, and the
  // address in the room they leave, up to a readable width. On a phone they
  // lie plain in the window's own bar, in two rows on an upright one. Without
  // control only the address and the number of tabs are left of them there,
  // and of an empty tab, which the start screen names, not the address either.
  const toolbar = (
    <div
      className="
        flex min-w-0 flex-col
        sm:flex-row sm:flex-wrap sm:items-stretch sm:justify-center sm:gap-2
      "
    >
      <div
        className={cn(
          `
            flex min-w-0 items-center gap-1 bg-surface-raised shadow-md
            sm:max-w-1/3 sm:p-1
            pointer-coarse:gap-0
            phone-stage:bg-transparent phone-stage:p-0 phone-stage:shadow-none
            desktop-stage:rounded-xl
          `,
          !held && "phone-stage:hidden",
        )}
      >
        <div
          role="group"
          aria-label="Browser tabs"
          className="
            flex min-w-0 gap-1 overflow-x-auto p-1
            max-sm:flex-1
          "
        >
          {page?.tabs.map((tab) => (
            <Button
              key={tab.index}
              variant="ghost"
              size="sm"
              aria-pressed={tab.active}
              disabled={!held}
              title={tab.title}
              className="
                max-sm:grow
                phone-stage:aria-pressed:bg-secondary
                phone-stage:aria-pressed:text-secondary-foreground
                phone-stage:aria-pressed:hover:bg-accent
                phone-stage:aria-pressed:hover:text-accent-foreground
                phone-stage:aria-pressed:active:bg-accent
                phone-stage:aria-pressed:active:text-accent-foreground
              "
              onClick={() => {
                if (!tab.active) {
                  act({ type: "tab", index: tab.index });
                }
              }}
            >
              <span className="max-w-24 truncate">
                {tab.title === "" ? `Tab ${String(tab.index + 1)}` : tab.title}
              </span>
            </Button>
          ))}
        </div>
        <Button
          variant="ghost"
          size="icon"
          aria-label="Close tab"
          title="Close tab"
          disabled={!held || !severalTabs}
          className={cn(!severalTabs && "phone-stage:hidden")}
          onClick={() => {
            act({ type: "close_tab" });
          }}
        >
          <X aria-hidden="true" className="size-4" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          aria-label="New tab"
          title="New tab"
          aria-pressed={forNewTab}
          disabled={!held}
          onClick={() => {
            if (forNewTab) {
              stopEntering();
            } else {
              setForNewTab(true);
              setDraft("");
              setRefused(false);
              address.current?.focus();
            }
          }}
        >
          <Plus aria-hidden="true" className="size-4" />
        </Button>
      </div>

      <div
        className="
          flex w-full min-w-0 items-center gap-1 bg-surface-raised shadow-md
          sm:flex-1 sm:p-1
          lg:w-1/2 lg:flex-none
          xl:w-1/3
          phone-stage:bg-transparent phone-stage:p-0 phone-stage:shadow-none
          desktop-stage:rounded-xl
        "
      >
        <div
          role="group"
          aria-label="Page navigation"
          className={cn(
            `
              flex shrink-0 gap-1
              pointer-coarse:gap-0
            `,
            !held && "phone-stage:hidden",
          )}
        >
          <Button
            variant="ghost"
            size="icon"
            aria-label="Back"
            title="Back"
            disabled={!held}
            className="pointer-coarse:max-sm:w-10"
            onClick={() => {
              act({ type: "back" });
            }}
          >
            <ArrowLeft aria-hidden="true" className="size-4" />
          </Button>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Forward"
            title="Forward"
            disabled={!held}
            className="pointer-coarse:max-sm:w-10"
            onClick={() => {
              act({ type: "forward" });
            }}
          >
            <ArrowRight aria-hidden="true" className="size-4" />
          </Button>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Reload"
            title="Reload"
            disabled={!held}
            className="pointer-coarse:max-sm:w-10"
            onClick={() => {
              act({ type: "reload" });
            }}
          >
            <RotateCw aria-hidden="true" className="size-4" />
          </Button>
        </div>
        <form
          noValidate
          className={cn(
            "flex min-w-0 flex-1 items-center gap-1",
            blank && !held && "phone-stage:hidden",
          )}
          onSubmit={onSubmit}
        >
          <Input
            ref={address}
            inputMode="url"
            enterKeyHint="go"
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            maxLength={MAX_ADDRESS}
            aria-label={forNewTab ? "Address for a new tab" : "Address"}
            aria-invalid={refused}
            aria-describedby={refused ? errorId : undefined}
            placeholder={
              forNewTab
                ? "Address for a new tab"
                : !blank
                  ? undefined
                  : held
                    ? "Enter an address"
                    : "New tab"
            }
            readOnly={!held}
            className={cn(
              "text-ellipsis",
              !held && "phone-stage:bg-transparent phone-stage:px-2",
            )}
            value={draft ?? (blank ? "" : (page?.url ?? ""))}
            onFocus={(event) => {
              event.currentTarget.select();
            }}
            onChange={(event) => {
              setDraft(event.target.value);
              setRefused(false);
            }}
          />
          {/* Without an address entered it only reloads, which has a button
              of its own beside it. */}
          <Button
            type="submit"
            variant="secondary"
            size="sm"
            disabled={!held}
            className={cn(draft === null && "phone-stage:hidden")}
          >
            Go
          </Button>
        </form>
        {!held && severalTabs ? (
          <p
            className="
              hidden shrink-0 px-2 text-xs text-muted-foreground
              phone-stage:block
            "
          >
            {page.tabs.length} tabs
          </p>
        ) : null}
      </div>
      {refused ? (
        <div
          className="
            flex max-w-full
            sm:basis-full sm:justify-center
          "
        >
          <p
            id={errorId}
            role="alert"
            className="
              bg-surface-raised px-3 py-2 text-xs text-destructive shadow-md
              phone-stage:bg-transparent phone-stage:px-2 phone-stage:py-1
              phone-stage:shadow-none
              desktop-stage:rounded-lg
            "
          >
            Enter an http or https address without a login in it.
          </p>
        </div>
      ) : null}
    </div>
  );

  const noticeText =
    notice === null ? null : (
      <p role="alert" className="text-xs text-warning">
        {notice}
      </p>
    );
  const ControlIcon = wanted ? LogOut : Hand;
  // "View only" says no more than the button to take control does.
  const quiet = control === "none" && notice === null;

  // There, what is said lies above the row of the source and the control,
  // with the keyboard's button beside it.
  const footer = (
    <>
      {failed ? (
        <p
          role="alert"
          className={cn(
            "min-w-0 text-xs text-destructive",
            expanded && "max-sm:order-first max-sm:basis-full",
          )}
        >
          {state.reason}
        </p>
      ) : (
        <div
          className={cn(
            "flex min-w-0 flex-auto flex-col text-xs",
            quiet
              ? "sr-only"
              : `
                max-sm:order-first max-sm:basis-3/4
                sm:phone-stage:flex-1
              `,
          )}
        >
          {phase === "live" ? (
            <p
              aria-live="polite"
              className={cn(
                held ? "font-medium text-warning" : "text-muted-foreground",
              )}
            >
              {controlLabel(state)}
            </p>
          ) : null}
          <p
            id={hintId}
            hidden={!held}
            className="
              text-muted-foreground
              phone-stage:hidden
            "
          >
            Shift+Esc returns control.
          </p>
          {noticeText}
        </div>
      )}
      {held ? (
        <Button
          variant="ghost"
          size="icon"
          aria-label="Open keyboard"
          title="Open keyboard"
          className="max-sm:order-first"
          onClick={focusEntry}
        >
          <Keyboard aria-hidden="true" className="size-4" />
        </Button>
      ) : null}
      {failed ? (
        <Button
          ref={toggle}
          variant="secondary"
          size="sm"
          className="ml-auto"
          onClick={onRetry}
        >
          <RotateCw aria-hidden="true" className="size-4" />
          Reconnect
        </Button>
      ) : (
        <Button
          ref={toggle}
          variant={wanted ? "default" : "secondary"}
          size="sm"
          className="ml-auto"
          disabled={phase !== "live"}
          onClick={toggleControl}
        >
          <ControlIcon aria-hidden="true" className="size-4" />
          {held
            ? "Return control"
            : wanted
              ? "Cancel takeover"
              : "Take control"}
        </Button>
      )}
    </>
  );

  return (
    <ViewerContent
      title={title}
      status={frameStatus(state)}
      interactive={held}
      onExit={giveBack}
      toolbar={expanded ? toolbar : undefined}
      footer={expanded || failed ? footer : (noticeText ?? undefined)}
    >
      <MonitorFrame
        role="region"
        aria-label="Browser page"
        aria-busy={!failed && (page === null || settling)}
        className={cn(
          "min-h-0 flex-1",
          held &&
            keyed &&
            `
              focus-within:outline-2 focus-within:outline-offset-2
              focus-within:outline-foreground
            `,
        )}
      >
        <canvas
          ref={canvas}
          role="img"
          aria-label={
            activeTab === undefined || activeTab.title === ""
              ? "Picture of the page"
              : `Picture of the page ${activeTab.title}`
          }
          className={cn(
            "absolute inset-0 h-full w-full object-contain",
            page === null && "invisible",
            failed && "opacity-50",
            held && "touch-none",
            held && settling && "cursor-progress",
          )}
          onMouseDown={(event) => {
            // Keeps the focus, and a phone's keyboard, in the hidden field.
            if (held) {
              event.preventDefault();
            }
          }}
          onPointerDown={(event) => {
            const secondary =
              event.button === 2 ||
              (event.button === 0 && event.ctrlKey && apple());
            if (
              !held ||
              !event.isPrimary ||
              (event.button !== 0 && !secondary)
            ) {
              return;
            }
            event.currentTarget.setPointerCapture(event.pointerId);
            press.current = {
              id: event.pointerId,
              startX: event.clientX,
              startY: event.clientY,
              touch: event.pointerType === "touch",
              secondary,
              blank,
              y: event.clientY,
              moved: false,
            };
          }}
          onPointerMove={(event) => {
            const started = press.current;
            if (started?.id !== event.pointerId) {
              return;
            }
            started.moved ||=
              Math.hypot(
                event.clientX - started.startX,
                event.clientY - started.startY,
              ) > CLICK_SLOP;
            if (started.moved && started.touch && !started.blank) {
              scroll(started.y - event.clientY);
              started.y = event.clientY;
            }
          }}
          onPointerUp={onPointerUp}
          onPointerCancel={() => {
            press.current = null;
          }}
          onContextMenu={(event) => {
            // Also of a long touch. The page may have a menu of its own.
            if (held) {
              event.preventDefault();
            }
          }}
        />
        {blank ? <BlankStart expanded={expanded} /> : null}
        {/* Takes the keys and the input method's text for the page. */}
        <div inert={!held} className="sr-only bottom-0 left-0">
          <Textarea
            ref={field}
            aria-label="Type on the page"
            aria-describedby={hintId}
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            onKeyDown={(event) => {
              const { nativeEvent } = event;
              const step = zoomKey(nativeEvent);
              if (step !== null) {
                // Or the browser around would zoom croffle as well.
                event.preventDefault();
                zoom(step);
                return;
              }
              // An Enter pressed before the composition ended belongs to the
              // input method; should it break the line too, `onEdit` sees it.
              if (
                nativeEvent.isComposing ||
                (event.key === "Enter" && event.timeStamp <= composedAt.current)
              ) {
                return;
              }
              const key = pageKey(nativeEvent);
              if (key !== null) {
                event.preventDefault();
                actOnPage({ type: "press", key }, event.repeat);
              }
            }}
            onContextMenu={(event) => {
              // By key; the node knows none for a page's own menu.
              event.preventDefault();
            }}
            onInput={() => {
              if (!composing.current) {
                flush();
              }
            }}
            onCompositionStart={() => {
              composing.current = true;
            }}
            onCompositionUpdate={(event) => {
              setPreedit(event.data);
            }}
            onCompositionEnd={(event) => {
              composing.current = false;
              composedAt.current = event.timeStamp;
              setPreedit("");
              flush();
            }}
            onBlur={() => {
              // Not every browser ends the composition first.
              composing.current = false;
              setPreedit("");
              flush();
            }}
          />
        </div>
        <div
          aria-live="polite"
          className="pointer-events-none absolute top-2 right-2"
        >
          {zoomed === null ? null : (
            <p
              className="
                rounded-md bg-surface-raised px-2 py-1 text-sm text-foreground
                tabular-nums shadow-sm
              "
            >
              {zoomed.percent}%
            </p>
          )}
        </div>
        {preedit === "" ? null : (
          <p
            aria-hidden="true"
            className="
              pointer-events-none absolute bottom-2 left-2 max-w-full truncate
              rounded-md bg-surface-raised px-2 py-1 text-sm text-foreground
              shadow-sm
            "
          >
            {preedit}
          </p>
        )}
      </MonitorFrame>
    </ViewerContent>
  );
}
