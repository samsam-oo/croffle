import { ArrowLeft, ArrowRight, Keyboard, Plus, RotateCw } from "lucide-react";
import {
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";

import { particle, t } from "../../i18n";
import { apple, Button, cn, Textarea } from "../../ui";
import { zoomKey, type ZoomStep } from "../../zoom";
import { useLocalAction } from "../chat/manageLocal";
import type { Bot } from "../connection";
import { MonitorFrame, ViewerNotice } from "../screen/Monitor";
import {
  useViewerLayout,
  useViewerMotion,
  ViewerContent,
  type ViewerProps,
  type ViewerStatus,
} from "../screen/ViewerFrame";
import { AddressField } from "./AddressField";
import { BlankStart } from "./BlankStart";
import { ControlButton } from "./ControlButton";
import {
  type BrowserAction,
  nextZoom,
  pageKey,
  pagePoint,
  pictureScale,
  pictureZoom,
  typedParts,
  webAddress,
} from "./input";
import { painter } from "./painter";
import {
  type BrowserSession,
  type BrowserState,
  type BrowserTab,
  CONNECTING,
  LOST,
  openBrowser,
  picturedTab,
} from "./session";
import { TabCards } from "./TabCards";
import { BLANK_URL, tabName } from "./tabs";
import { type TabActions, TabStrip } from "./TabStrip";
import { Tool } from "./Tool";
import { usePictureZoom } from "./usePictureZoom";

/** How far a press may wander and still be a click, in CSS pixels. */
const CLICK_SLOP = 8;
/** Page pixels of one wheel line, for wheels that count in lines. */
const WHEEL_LINE = 16;
/** How long the zoom just chosen is shown. */
const ZOOM_SHOWN_MS = 1500;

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

/**
 * Where the bot acts now, by the `tab` shown: in it (`here`), in another one,
 * or in none. The tabs tell of every chat's work; `working` is that of the
 * chat the view is in, which also counts where they do not tell.
 */
function workplace(
  tab: BrowserTab | undefined,
  tabs: readonly BrowserTab[],
  chat: string,
  working: boolean,
): "here" | "elsewhere" | null {
  if (tab?.busy === true) {
    return "here";
  }
  if (tabs.some(({ busy }) => busy)) {
    return "elsewhere";
  }
  if (!working) {
    return null;
  }
  return (
    tabs.some((other) => other.chat === chat)
      ? tab?.chat === chat
      : tab?.active !== false
  )
    ? "here"
    : "elsewhere";
}

/**
 * What the view of `bot`'s browser does. `work` is where the bot acts, and
 * `chat` what the chat is called that has the tab shown, if one has.
 */
function viewStatus(
  { phase, page, control, settling }: BrowserState,
  bot: Bot,
  work: ReturnType<typeof workplace>,
  chat: string | null,
): ViewerStatus {
  if (phase === "failed") {
    return { label: t("screen.disconnected"), tone: "failed" };
  }
  if (phase === "connecting") {
    return { label: t("screen.connecting"), tone: "pending" };
  }
  switch (control) {
    case "taking":
      return {
        label: t("browser.status.taking", {
          who: particle(bot.name, "을", "를"),
        }),
        tone: "pending",
      };
    case "held":
      return {
        label: settling
          ? t("browser.status.settling")
          : t("browser.status.control", {
              who: particle(bot.name, "은", "는"),
            }),
        tone: "control",
      };
    case "returning":
      return { label: t("browser.status.returning"), tone: "pending" };
    case "none":
      break;
  }
  if (page === null) {
    return { label: t("browser.status.starting"), tone: "pending" };
  }
  if (work === null) {
    return { label: t("screen.viewOnly"), tone: "idle" };
  }
  if (work === "here" && chat !== null) {
    return {
      label: t("browser.working"),
      tone: "working",
      work: { bot: bot.name, chat: chat === bot.name ? null : chat },
    };
  }
  const who = particle(bot.name, "이", "가");
  return {
    label:
      work === "elsewhere"
        ? t("browser.status.elsewhere", { who })
        : t("screen.working", { who }),
    tone: "working",
  };
}

/**
 * One connection to the browser of `bot`, the default one or, with a
 * `nodeId`, the one on that node, shown in the shell of the Screen panel.
 * It is view only until the user takes control in the large view; the bot
 * cannot use the browser meanwhile. Without control the user can look at other
 * tabs, which leaves the bot in its own. Leaving the large view gives control
 * back, or takes back the request for it, and follows the bot again: in the tab
 * of the chat the view is in, where the engine tells which one that is.
 * Unmounting ends the connection. A lost one is not resumed by itself. The
 * parent remounts it (through `key`) for a new session, bot, or browser, and
 * takes it away once the engine ended it because nobody used the browser
 * (`onIdle`). `onUse` hears of all that the engine counts as use: opening it,
 * control, and input.
 *
 * An empty tab shows a start screen instead. Its page gets no input: there,
 * the address is what the user can enter something in.
 */
export function BrowserViewer({
  bot,
  nodeId,
  chat,
  chatTitle,
  title,
  deviceKey,
  expanded,
  onRetry,
  worker,
  onIdle,
  onUse,
}: ViewerProps & {
  readonly bot: Bot;
  /** Null for the default browser. */
  readonly nodeId: number | null;
  /** The ID of the chat the view is in. */
  readonly chat: string;
  /** What the chat with this ID is called; null for one unknown here. */
  readonly chatTitle: (chat: string) => string | null;
  readonly onIdle: () => void;
  readonly onUse?: () => void;
}) {
  const botId = bot.id;
  const layout = useViewerLayout();
  const hintId = useId();
  const canvas = useRef<HTMLCanvasElement>(null);
  /** Around the canvas, for the zoom that only the user sees. */
  const layer = useRef<HTMLDivElement>(null);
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

  const { phase, control, page, viewing, settling, notice } = state;
  // Control never follows into the small view, not even until the session,
  // which an effect below tells, has given it back.
  const held = expanded && control === "held";
  const wanted = held || (expanded && control === "taking");
  const failed = phase === "failed";
  const tabs = page?.tabs ?? [];
  /** The tab in the picture, and the one that is to be in it. */
  const drawnTab = page === null ? undefined : picturedTab(page);
  const tab =
    viewing === null
      ? tabs.find(({ active }) => active)
      : tabs.find(({ id }) => id === viewing);
  // Until its picture comes, only the list of tabs says where it is.
  const url = (tab === drawnTab ? page?.url : (tab?.url ?? page?.url)) ?? "";
  const picture = usePictureZoom(
    layer,
    canvas,
    `${layout}:${String(drawnTab?.id ?? drawnTab?.index)}`,
  );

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
      chat,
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
  }, [nodeId, botId, chat, deviceKey]);

  // Drawing on the way would hold up the zoom.
  useViewerMotion((moving) => {
    session.current?.hold(moving);
  });

  useEffect(() => {
    if (!expanded) {
      session.current?.setControl(false);
      // Small, there are no tabs to tell which one is shown.
      session.current?.view(null);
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
    const from =
      askedZoom.current ?? pictureZoom(canvas.current?.width ?? 0, page?.width);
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

  const showTab = (next: BrowserTab) => {
    if (held) {
      act({ type: "tab", index: next.index });
    } else {
      session.current?.view(next.id);
    }
  };
  const closeTab = ({ id }: BrowserTab) => {
    act({ type: "close_tab", ...(id === null ? {} : { tab: id }) });
  };

  // Only a press of the user's own takes control.
  useLocalAction("offer_takeover", () => {
    if (phase !== "live" || wanted) {
      throw new Error(t("browser.act.none"));
    }
    if (!expanded) {
      throw new Error(t("browser.act.small"));
    }
    toggle.current?.focus({ preventScroll: true });
  });
  useLocalAction("return_control", () => {
    if (!wanted) {
      throw new Error(t("browser.act.notControlled"));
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
    const { target } = event;
    if (
      layout === "beside" &&
      !event.shiftKey &&
      !(
        target instanceof Element &&
        target.closest("[data-slot=viewer-window]") !== null
      )
    ) {
      // It is meant for the chat, which stays in use beside it.
      return;
    }
    const onPage = target === field.current;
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

  /** Fingers can enlarge the picture; without control one alone moves it. */
  const zooms = expanded && !failed && !blank;

  const onPointerUp = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    picture.up(event, zooms && !held);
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

  const onSubmit = () => {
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

  const enterNewTab = () => {
    setForNewTab(true);
    setDraft("");
    setRefused(false);
  };

  const live = phase === "live";
  /** The tab in view has no page, which the start screen says. */
  const empty = url === BLANK_URL && (blank || tab !== drawnTab);
  const reason = held ? null : t("browser.needsControl");
  const chatOf = (one: BrowserTab | undefined) =>
    one === undefined || one.chat === null
      ? null
      : (chatTitle(one.chat) ?? bot.name);
  const tabActions: TabActions = {
    tabs,
    pictured: tab,
    bot,
    chatOf,
    held,
    canShow: held || (live && page?.named === true),
    reason,
    onShow: showTab,
    onClose: closeTab,
  };
  const phone = layout === "phone";
  const history = (
    <>
      <Tool
        icon={ArrowLeft}
        label={t("browser.back")}
        reason={reason}
        disabled={!live || (tab === drawnTab && page?.back === false)}
        strong={held}
        large={phone}
        onPress={() => {
          act({ type: "back" });
        }}
      />
      <Tool
        icon={ArrowRight}
        label={t("browser.forward")}
        reason={reason}
        disabled={!live || (tab === drawnTab && page?.forward === false)}
        strong={held}
        large={phone}
        onPress={() => {
          act({ type: "forward" });
        }}
      />
    </>
  );
  const addressField = (
    <AddressField
      field={address}
      url={empty ? "" : url}
      empty={empty}
      held={held}
      draft={draft}
      forNewTab={forNewTab}
      refused={refused}
      onDraft={(next) => {
        setDraft(next);
        setRefused(false);
      }}
      onSubmit={onSubmit}
    />
  );

  return (
    <ViewerContent
      title={title}
      status={viewStatus(
        state,
        bot,
        workplace(tab, tabs, chat, worker !== null),
        chatOf(tab),
      )}
      interactive={held}
      onExit={giveBack}
      control={
        layout === "small" || failed ? undefined : (
          <ControlButton
            button={toggle}
            state={held ? "held" : wanted ? "taking" : "none"}
            who={bot.name}
            hintId={hintId}
            disabled={!live}
            onPress={toggleControl}
          />
        )
      }
      {...(phone
        ? {
            address: addressField,
            ...(held
              ? {
                  tools: (
                    <div
                      role="group"
                      aria-label={t("browser.navigation")}
                      className="flex shrink-0 gap-1"
                    >
                      {history}
                      <Tool
                        icon={Keyboard}
                        label={t("browser.keyboard")}
                        strong
                        large
                        onPress={focusEntry}
                      />
                    </div>
                  ),
                }
              : {}),
            ...(live && page !== null
              ? {
                  overview: {
                    count: tabs.length,
                    cards: (close) => (
                      <TabCards
                        {...tabActions}
                        working={worker !== null}
                        load={(id) =>
                          session.current?.thumbnail(id) ??
                          Promise.reject(new Error("There is no view."))
                        }
                        onDone={close}
                      />
                    ),
                    newTab: (close) => (
                      <Button
                        variant="secondary"
                        aria-disabled={reason !== null || undefined}
                        title={reason ?? undefined}
                        className="
                          rounded-full
                          aria-disabled:cursor-default
                          aria-disabled:hover:bg-secondary
                          aria-disabled:active:bg-secondary
                        "
                        onClick={() => {
                          if (reason !== null) {
                            return;
                          }
                          // Within the press, or a phone keeps its keyboard.
                          flushSync(() => {
                            close();
                            enterNewTab();
                          });
                          address.current?.focus();
                        }}
                      >
                        <Plus aria-hidden="true" className="size-4" />
                        {t("browser.newTab")}
                      </Button>
                    ),
                  },
                }
              : {}),
          }
        : layout === "small"
          ? {}
          : {
              ...(page === null
                ? {}
                : {
                    tabs: <TabStrip {...tabActions} ownChat={chat} />,
                    add: (
                      <Tool
                        icon={Plus}
                        label={t("browser.newTab")}
                        reason={reason}
                        pressed={forNewTab}
                        strong={held}
                        onPress={() => {
                          if (forNewTab) {
                            stopEntering();
                          } else {
                            enterNewTab();
                            address.current?.focus();
                          }
                        }}
                      />
                    ),
                    listed: tabs.map((one) => ({
                      key: one.id ?? String(one.index),
                      title: tabName(one),
                      detail: [t("screen.browser"), chatOf(one)]
                        .filter((word) => word !== null)
                        .join(" · "),
                      current: one === tab,
                      show: () => {
                        if (one !== tab && tabActions.canShow) {
                          showTab(one);
                        }
                      },
                    })),
                  }),
              navigation: (
                <div className="flex min-w-0 flex-1 items-center gap-2">
                  <div
                    role="group"
                    aria-label={t("browser.navigation")}
                    className="flex shrink-0"
                  >
                    {history}
                    <Tool
                      icon={RotateCw}
                      label={t("browser.reload")}
                      reason={reason}
                      disabled={!live}
                      strong={held}
                      onPress={() => {
                        act({ type: "reload" });
                      }}
                    />
                  </div>
                  {addressField}
                </div>
              ),
            })}
    >
      <MonitorFrame
        role="region"
        aria-label={t("browser.page")}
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
        <div ref={layer} className="absolute inset-0 origin-top-left">
          <canvas
            ref={canvas}
            role="img"
            aria-label={
              drawnTab === undefined
                ? t("browser.picture")
                : t("browser.pictureOf", { tab: tabName(drawnTab) })
            }
            className={cn(
              "absolute inset-0 h-full w-full object-contain",
              page === null && "invisible",
              // Its white would shine through at the round corners, but it
              // still takes the presses.
              blank && "opacity-0",
              expanded && "touch-none",
              held && settling && "cursor-progress",
            )}
            onMouseDown={(event) => {
              // Keeps the focus, and a phone's keyboard, in the hidden field.
              if (held) {
                event.preventDefault();
              }
            }}
            onPointerDown={(event) => {
              const touch = event.pointerType === "touch";
              if (zooms && touch) {
                event.currentTarget.setPointerCapture(event.pointerId);
                if (picture.down(event)) {
                  press.current = null;
                  return;
                }
              }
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
                touch,
                secondary,
                blank,
                y: event.clientY,
                moved: false,
              };
            }}
            onPointerMove={(event) => {
              picture.move(event, !held);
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
            onPointerCancel={(event) => {
              picture.cancel(event);
              press.current = null;
            }}
            onContextMenu={(event) => {
              // Also of a long touch. The page may have a menu of its own.
              if (held) {
                event.preventDefault();
              }
            }}
          />
        </div>
        {failed ? (
          <div role="alert">
            <ViewerNotice
              over
              title={t("browser.lost")}
              action={
                <Button
                  ref={toggle}
                  size="sm"
                  className="gap-2 rounded-full px-4 text-sm"
                  onClick={onRetry}
                >
                  <RotateCw aria-hidden="true" className="size-4" />
                  {t("screen.reconnect")}
                </Button>
              }
            >
              {state.reason === null || state.reason === LOST ? null : (
                <p className="max-w-full text-xs text-muted-foreground">
                  {t(state.reason)}
                </p>
              )}
            </ViewerNotice>
          </div>
        ) : blank ? (
          <BlankStart held={held} />
        ) : null}
        {notice === null ? null : (
          <div
            className="
              pointer-events-none absolute inset-x-2 top-2 flex justify-center
            "
          >
            <p
              role="alert"
              className="
                rounded-lg bg-popover px-3 py-2 text-xs text-warning shadow-md
              "
            >
              {t(notice)}
            </p>
          </div>
        )}
        {/* Takes the keys and the input method's text for the page. */}
        <div inert={!held} className="sr-only bottom-0 left-0">
          <Textarea
            ref={field}
            aria-label={t("browser.type")}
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
