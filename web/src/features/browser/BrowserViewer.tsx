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
  type SubmitEvent,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
} from "react";

import { Button, cn, Input, Textarea } from "../../ui";
import type { Bot } from "../connection";
import type { Step } from "../screen/lifecycle";
import { Moire, MonitorFrame } from "../screen/Monitor";
import { ViewerFrame, type ViewerProps } from "../screen/ViewerFrame";
import {
  type BrowserAction,
  MAX_ADDRESS,
  pageKey,
  pagePoint,
  pictureScale,
  typedParts,
  webAddress,
} from "./input";
import {
  type BrowserSession,
  type BrowserState,
  CONNECTING,
  openBrowser,
} from "./session";

/** How far a press may wander and still be a click, in CSS pixels. */
const CLICK_SLOP = 8;
/** Page pixels of one wheel line, for wheels that count in lines. */
const WHEEL_LINE = 16;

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
  /** Where a touch last scrolled to. */
  y: number;
  moved: boolean;
}

/** A step of the bot's work the chat wants a picture of. */
interface Awaited {
  readonly step: Step;
  /** The next picture drawn was asked for after the step ended. */
  readonly fresh: boolean;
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
      return "Waiting for the bot to finish its step";
    case "held":
      return settling ? "Waiting for the page" : "You have control";
    case "returning":
      return "Returning control";
  }
}

/**
 * One connection to the browser of `bot` on the node, in the same frame as
 * the screen of a node. It is view only until the user takes control in the
 * large view; the bot cannot use the browser meanwhile. Leaving the large
 * view gives control back, or takes back the request for it, and unmounting
 * ends the connection. A lost connection is not resumed by itself. The
 * parent remounts it (through `key`) for a new session, bot, or node.
 */
export function BrowserViewer({
  bot,
  ...viewer
}: ViewerProps & { readonly bot: Bot }) {
  const { deviceKey, expanded, step } = viewer;
  const nodeId = viewer.node.id;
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
  /** Shift+Esc gave control back and may still be held down. */
  const escaped = useRef(false);
  const awaited = useRef<Awaited | null>(null);
  const [state, setState] = useState(CONNECTING);
  /** Text of an input method still being composed. */
  const [preedit, setPreedit] = useState("");
  /** The address being entered; null shows the page's own. */
  const [draft, setDraft] = useState<string | null>(null);
  const [forNewTab, setForNewTab] = useState(false);
  const [refused, setRefused] = useState(false);

  const { phase, control, page, settling, notice } = state;
  // The small view never has control, not even until it is given back.
  const held = expanded && control === "held";
  const wanted = held || (expanded && control === "taking");
  const failed = phase === "failed";
  const activeTab = page?.tabs.find((tab) => tab.active);

  // What was being entered ends with the control, however that ended.
  if (!held && (draft !== null || forNewTab || refused || preedit !== "")) {
    setDraft(null);
    setForNewTab(false);
    setRefused(false);
    setPreedit("");
  }

  const settle = useEffectEvent(
    (ended: Step, picture: HTMLCanvasElement | null) => {
      viewer.onStep(ended, picture);
    },
  );
  const onDrawn = useEffectEvent(() => {
    const due = awaited.current;
    if (due === null) {
      return;
    }
    if (due.fresh) {
      awaited.current = null;
      viewer.onStep(due.step, canvas.current);
    } else {
      // This one may have been on its way before the step ended. The next is
      // asked for only now.
      awaited.current = { step: due.step, fresh: true };
    }
  });

  useEffect(() => {
    const opened = openBrowser({
      nodeId,
      botId: BigInt(botId),
      deviceKey,
      draw: async (picture) => {
        await drawPicture(canvas.current, picture);
        onDrawn();
      },
      onState: setState,
    });
    session.current = opened;
    return () => {
      opened.close();
      session.current = null;
    };
  }, [nodeId, botId, deviceKey]);

  // From asking for control until it is back, no picture is the bot's.
  const blocked = failed || control !== "none";
  useEffect(() => {
    if (step === null) {
      return;
    }
    if (blocked) {
      settle(step, null);
      return;
    }
    awaited.current = { step, fresh: false };
    return () => {
      awaited.current = null;
    };
  }, [step, blocked]);

  useEffect(() => {
    if (!expanded) {
      session.current?.setControl(false);
    }
  }, [expanded]);

  useEffect(() => {
    const input = field.current;
    if (held) {
      input?.focus({ preventScroll: true });
    } else if (wasHeld.current) {
      composing.current = false;
      press.current = null;
      scrollRest.current = 0;
      if (input !== null) {
        input.value = "";
      }
      // The field may have left with the focus; the button takes it.
      const focused = document.activeElement;
      if (focused === null || focused === document.body || focused === input) {
        toggle.current?.focus({ preventScroll: true });
      }
    }
    wasHeld.current = held;
  }, [held]);

  const act = (action: BrowserAction, repeat = false) =>
    held && (session.current?.act(action, repeat) ?? false);

  /** Sends the text in the hidden field and empties it. */
  const flush = () => {
    const input = field.current;
    if (input === null || input.value === "") {
      return;
    }
    const { value } = input;
    input.value = "";
    for (const text of typedParts(value)) {
      if (!act({ type: "type", text })) {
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
      act({ type: "scroll", delta });
    }
  };

  const giveBack = () => {
    session.current?.setControl(false);
    toggle.current?.focus({ preventScroll: true });
  };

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
    event.stopPropagation();
    if (event.shiftKey) {
      event.preventDefault();
      escaped.current = true;
      giveBack();
    } else if (event.isComposing) {
      return;
    } else if (event.target === field.current) {
      event.preventDefault();
      act({ type: "press", key: "Escape" }, event.repeat);
    } else {
      event.preventDefault();
      stopEntering();
    }
  });
  useEffect(() => {
    if (!expanded) {
      return;
    }
    const listener = (event: KeyboardEvent) => {
      onEscape(event);
    };
    window.addEventListener("keydown", listener, true);
    return () => {
      window.removeEventListener("keydown", listener, true);
    };
  }, [expanded]);

  // A phone keyboard edits without naming the key. The field is empty then,
  // so nothing would change in it; React has no event for this.
  const onEdit = useEffectEvent((event: InputEvent) => {
    const key = EDIT_KEYS[event.inputType];
    if (key !== undefined && !event.isComposing && !composing.current) {
      event.preventDefault();
      act({ type: "press", key });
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
    const element = event.currentTarget;
    const point = pagePoint(
      element.getBoundingClientRect(),
      element,
      started.startX,
      started.startY,
    );
    if (point !== null) {
      commit();
      act({ type: "pointer", ...point });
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

  // One row where there is room for both groups, two on an upright phone.
  const toolbar = (
    <div
      className="
        flex min-w-0 flex-col gap-1
        sm:flex-row sm:flex-wrap sm:items-center
      "
    >
      <div
        className="
          flex min-w-0 items-center gap-1
          sm:flex-1
        "
      >
        <div
          role="group"
          aria-label="Browser tabs"
          className="flex min-w-0 flex-1 gap-1 overflow-x-auto p-1"
        >
          {page?.tabs.map((tab) => (
            <Button
              key={tab.index}
              variant="ghost"
              size="sm"
              aria-pressed={tab.active}
              disabled={!held}
              title={tab.title}
              onClick={() => {
                if (!tab.active) {
                  act({ type: "tab", index: tab.index });
                }
              }}
              className="max-w-1/3 min-w-0 shrink-0"
            >
              <span className="truncate">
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
          disabled={!held || page === null || page.tabs.length < 2}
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
          flex min-w-0 items-center gap-1
          sm:flex-1
        "
      >
        <div role="group" aria-label="Page navigation" className="flex gap-1">
          <Button
            variant="ghost"
            size="icon"
            aria-label="Back"
            title="Back"
            disabled={!held}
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
            onClick={() => {
              act({ type: "reload" });
            }}
          >
            <RotateCw aria-hidden="true" className="size-4" />
          </Button>
        </div>
        <form
          noValidate
          className="flex min-w-0 flex-1 items-center gap-2"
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
            placeholder={forNewTab ? "Address for a new tab" : undefined}
            readOnly={!held}
            value={draft ?? page?.url ?? ""}
            onFocus={(event) => {
              event.currentTarget.select();
            }}
            onChange={(event) => {
              setDraft(event.target.value);
              setRefused(false);
            }}
          />
          <Button type="submit" variant="secondary" size="sm" disabled={!held}>
            Go
          </Button>
        </form>
      </div>
      {refused ? (
        <p
          id={errorId}
          role="alert"
          className="w-full text-xs text-destructive"
        >
          Enter an http or https address without a login in it.
        </p>
      ) : null}
    </div>
  );

  const footer = (
    <>
      {failed ? (
        <p role="alert" className="min-w-0 text-xs text-destructive">
          {state.reason}
        </p>
      ) : (
        <div className="flex min-w-0 flex-1 flex-col text-xs">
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
          <p id={hintId} hidden={!held} className="text-muted-foreground">
            The bot cannot use this browser until you return control. Press
            Shift+Esc to return it.
          </p>
          {notice === null ? null : (
            <p role="alert" className="text-warning">
              {notice}
            </p>
          )}
        </div>
      )}
      {held ? (
        <Button
          variant="ghost"
          size="icon"
          aria-label="Open keyboard"
          title="Open keyboard"
          onClick={() => {
            field.current?.focus({ preventScroll: true });
          }}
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
          onClick={viewer.onRetry}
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
          onClick={() => {
            if (wanted) {
              giveBack();
            } else {
              session.current?.setControl(true);
            }
          }}
        >
          {wanted ? (
            <LogOut aria-hidden="true" className="size-4" />
          ) : (
            <Hand aria-hidden="true" className="size-4" />
          )}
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
    <ViewerFrame
      viewer={viewer}
      status={frameStatus(state)}
      interactive={held}
      onExit={giveBack}
      toolbar={expanded ? toolbar : undefined}
      footer={expanded || failed ? footer : undefined}
    >
      <MonitorFrame
        role="region"
        aria-label="Browser page"
        aria-busy={!failed && (page === null || settling)}
        className={cn(
          "aspect-auto min-h-0 flex-1 rounded-lg",
          held &&
            `
              outline-2 outline-offset-2 outline-warning/50
              focus-within:outline-warning
            `,
        )}
      >
        {page === null ? <Moire /> : null}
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
            if (!held || !event.isPrimary || event.button !== 0) {
              return;
            }
            event.currentTarget.setPointerCapture(event.pointerId);
            press.current = {
              id: event.pointerId,
              startX: event.clientX,
              startY: event.clientY,
              touch: event.pointerType === "touch",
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
            if (started.moved && started.touch) {
              scroll(started.y - event.clientY);
              started.y = event.clientY;
            }
          }}
          onPointerUp={onPointerUp}
          onPointerCancel={() => {
            press.current = null;
          }}
        />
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
                act({ type: "press", key }, event.repeat);
              }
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
    </ViewerFrame>
  );
}
