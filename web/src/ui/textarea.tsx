import {
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  type ComponentProps,
} from "react";

import { cn } from "./cn";

export type TextareaProps = ComponentProps<"textarea">;

/** Whether the browser sizes a field to its content (`field-sizing`). */
function sizesItself(): boolean {
  return typeof CSS !== "undefined" && CSS.supports("field-sizing", "content");
}

/**
 * Sets `rows` to the lines the text fills, never fewer than `min`, for
 * browsers without `field-sizing` (Safari before 26.2). The `max-h-*` cap
 * still applies, and the field scrolls beyond it.
 */
function fitRows(input: HTMLTextAreaElement, min: number) {
  const style = getComputedStyle(input);
  const line = Number.parseFloat(style.lineHeight);
  if (Number.isNaN(line) || line <= 0) {
    return;
  }
  const padding =
    Number.parseFloat(style.paddingTop) +
    Number.parseFloat(style.paddingBottom);
  // Measured at the fewest rows, so the field also shrinks; the scroll
  // position survives the brief change. The box around it keeps its height
  // meanwhile: what scrolls beside it, as a chat at its end, would move to
  // fill the room and not move back.
  const { scrollTop, parentElement: box } = input;
  const held = box?.style.minHeight ?? "";
  if (box !== null) {
    box.style.minHeight = getComputedStyle(box).height;
  }
  input.rows = min;
  const rows = Math.round((input.scrollHeight - padding) / line);
  if (box !== null) {
    box.style.minHeight = held;
  }
  input.rows = Math.max(min, rows);
  input.scrollTop = scrollTop;
}

/**
 * A multi-line text field. It grows with its content, through `field-sizing`
 * or, where the browser lacks it, by setting `rows` (never fewer than the
 * `rows` given, by default one) as the text changes or the field narrows;
 * it scrolls beyond about four lines (`max-h-24`), and on touch devices the
 * text grows to 16px so that mobile browsers do not zoom in on focus. Bound
 * the input with `maxLength`; Enter inserts a newline and never submits.
 */
export function Textarea({
  className,
  ref,
  rows,
  value,
  onInput,
  ...props
}: TextareaProps) {
  const own = useRef<HTMLTextAreaElement>(null);
  useImperativeHandle<HTMLTextAreaElement | null, HTMLTextAreaElement | null>(
    ref,
    () => own.current,
    [],
  );
  const min = rows ?? 1;
  // A controlled field fits whenever its value changes, typed or set.
  useLayoutEffect(() => {
    if (own.current !== null && !sizesItself()) {
      fitRows(own.current, min);
    }
  }, [value, min]);
  // Narrower, the same text wraps onto more lines.
  useEffect(() => {
    const input = own.current;
    if (
      input === null ||
      sizesItself() ||
      typeof ResizeObserver === "undefined"
    ) {
      return;
    }
    let width = input.clientWidth;
    let frame = 0;
    const observer = new ResizeObserver(() => {
      if (input.clientWidth !== width) {
        width = input.clientWidth;
        // After the observer's turn: a new height within it would loop.
        cancelAnimationFrame(frame);
        frame = requestAnimationFrame(() => {
          fitRows(input, min);
        });
      }
    });
    observer.observe(input);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [min]);
  return (
    <textarea
      ref={own}
      data-slot="textarea"
      className={cn(
        `
          flex field-sizing-content max-h-24 min-h-10 w-full min-w-0 resize-none
          overflow-y-auto rounded-lg bg-input px-3 py-2 text-base
          wrap-break-word whitespace-pre-wrap text-foreground transition-colors
          duration-150 ease-standard
          placeholder:text-muted-foreground
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-field-ring
          disabled:cursor-not-allowed disabled:opacity-50
          aria-invalid:inset-ring-2 aria-invalid:inset-ring-destructive
          pointer-coarse:min-h-11 pointer-coarse:text-lg
        `,
        className,
      )}
      rows={min}
      value={value}
      onInput={(event) => {
        // An uncontrolled field has no value to watch.
        if (value === undefined && !sizesItself()) {
          fitRows(event.currentTarget, min);
        }
        onInput?.(event);
      }}
      {...props}
    />
  );
}
