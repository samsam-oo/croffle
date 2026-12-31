import { Code, Workflow } from "lucide-react";
import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { useT } from "../../i18n";
import { Button, Tooltip } from "../../ui";
import { draw, picture, type Drawing } from "./drawing";
import { ImageViewer } from "./ImageViewer";

/** The theme that shows, which is a class of <html> (theme.ts). */
function isDark(): boolean {
  return document.documentElement.classList.contains("dark");
}

function subscribeTheme(onChange: () => void): () => void {
  const observer = new MutationObserver(onChange);
  observer.observe(document.documentElement, { attributeFilter: ["class"] });
  return () => {
    observer.disconnect();
  };
}

/**
 * How wide `box`, which has `max-w-full`, can get. A message is only as wide
 * as what is in it, so for a moment that is something very wide.
 */
function roomFor(box: HTMLElement): number {
  box.classList.add("w-screen");
  const width = box.clientWidth;
  box.classList.remove("w-screen");
  return width;
}

/**
 * Starts a diagram that goes down, and is too wide, at its middle, where such
 * a one mostly begins.
 */
function startInMiddle(scroller: HTMLElement | null): void {
  if (scroller !== null && scroller.scrollHeight > scroller.scrollWidth) {
    scroller.scrollLeft = (scroller.scrollWidth - scroller.clientWidth) / 2;
  }
}

/**
 * A complete ```mermaid block of a message as the diagram it describes, at
 * its natural size: a wide one scrolls sideways, and pressing it shows it
 * large. A button swaps it for `code`, the block as written, which also shows
 * until the diagram is drawn and stays if it can't be. Loaded only with the
 * first such block (Markdown.tsx).
 */
export default function Diagram({
  source,
  code,
}: {
  readonly source: string;
  readonly code: ReactNode;
}) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const [drawing, setDrawing] = useState<Drawing | null>(null);
  const [asCode, setAsCode] = useState(false);
  const [open, setOpen] = useState(false);
  const dark = useSyncExternalStore(subscribeTheme, isDark);

  // Before the first paint, so one drawn before never shows as code first.
  useLayoutEffect(() => {
    if (box.current === null) return;
    return draw(
      {
        source,
        font: getComputedStyle(document.documentElement).getPropertyValue(
          "--font-sans",
        ),
        room: roomFor(box.current),
      },
      setDrawing,
    );
  }, [source]);

  const image = useMemo(
    () =>
      drawing === null
        ? null
        : { key: String(dark), src: picture(drawing.svg) },
    [drawing, dark],
  );

  return (
    <div ref={box} className="max-w-full">
      {drawing === null || image === null ? (
        code
      ) : (
        <>
          {asCode ? (
            code
          ) : (
            <div
              ref={startInMiddle}
              className="
                flex overflow-x-auto rounded-lg bg-background
                has-focus-visible:outline-2 has-focus-visible:outline-offset-2
                has-focus-visible:outline-ring
              "
            >
              <Button
                ref={opener}
                variant="ghost"
                aria-label={t("chat.diagram.open", { type: drawing.type })}
                onClick={() => {
                  setOpen(true);
                }}
                className="
                  mx-auto rounded-lg p-0
                  focus-visible:outline-transparent
                "
              >
                {/* Not itself what is touched, or iOS offers to save it. */}
                <img
                  src={image.src}
                  alt=""
                  data-picture=""
                  width={drawing.width}
                  height={drawing.height}
                  onError={() => {
                    setDrawing(null);
                  }}
                  className="pointer-events-none max-w-max"
                />
              </Button>
            </div>
          )}
          <div
            // As far from the bubble's side as from its bottom.
            className="
              -mr-1 flex justify-end
              lg:-mr-2
              pointer-coarse:-my-2
            "
          >
            <Tooltip
              label={t(asCode ? "chat.diagram.show" : "chat.diagram.showCode")}
              align="end"
            >
              {(trigger) => (
                <Button
                  {...trigger}
                  variant="ghost"
                  size="icon"
                  onClick={() => {
                    setAsCode(!asCode);
                  }}
                >
                  {asCode ? (
                    <Workflow aria-hidden="true" className="size-4" />
                  ) : (
                    <Code aria-hidden="true" className="size-4" />
                  )}
                </Button>
              )}
            </Tooltip>
          </div>
          <ImageViewer
            open={open}
            onOpenChange={setOpen}
            index={0}
            count={1}
            onIndexChange={() => undefined}
            url={image.src}
            alone={t("chat.diagram")}
            description={t("chat.diagram.description")}
            onReturnFocus={() => {
              opener.current?.focus();
            }}
          />
        </>
      )}
    </div>
  );
}
