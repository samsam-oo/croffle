import { useId, useLayoutEffect, useRef, type RefObject } from "react";

import type { Detail } from "./body";
import { Character } from "./character";
import type { Life } from "./life";
import type { Mood } from "./mood";

/** Resolves once the picture can take a place without a frame of nothing. */
async function decoded(image: HTMLImageElement): Promise<void> {
  try {
    await image.decode();
  } catch {
    // Its bitmap came in the meantime, or there is none to wait for.
    await image.decode().catch(() => undefined);
  }
}

/**
 * Has a figure answer the pointer on `avatar`. Nothing there is a control of
 * its own: what the avatar lies in gets every press as before.
 */
function answer(avatar: HTMLElement, life: Life): () => void {
  const listeners = new AbortController();
  const { signal } = listeners;
  const hover = (event: PointerEvent) => {
    // A finger has no place before it presses.
    if (event.pointerType === "touch") return;
    const { left, top, width, height } = avatar.getBoundingClientRect();
    if (width === 0 || height === 0) return;
    life.hover(
      ((event.clientX - left) / width) * 2 - 1,
      ((event.clientY - top) / height) * 2 - 1,
    );
  };
  avatar.addEventListener("pointerenter", hover, { signal });
  avatar.addEventListener("pointermove", hover, { signal });
  avatar.addEventListener(
    "pointerdown",
    ({ button }) => {
      if (button === 0) life.press();
    },
    { signal },
  );
  avatar.addEventListener(
    "pointerup",
    () => {
      life.release();
    },
    { signal },
  );
  const leave = () => {
    life.leave();
  };
  avatar.addEventListener("pointerleave", leave, { signal });
  avatar.addEventListener("pointercancel", leave, { signal });
  return () => {
    listeners.abort();
  };
}

/** The figure of `words` (see figureWords) alive: it moves, blinks and changes its face with the mood. */
export function LiveFigure({
  words,
  detail,
  mood,
  from,
  still,
  onStill,
}: {
  readonly words: string;
  readonly detail: Detail;
  readonly mood: Mood;
  /** The mood it shows first, that of the still picture before it. */
  readonly from: Mood;
  /**
   * The still picture of `mood`, if it is to come to rest as that. Once it
   * has, and that is ready to show, it calls `onStill`.
   */
  readonly still: RefObject<HTMLImageElement | null> | undefined;
  readonly onStill: () => void;
}) {
  const id = useId();
  const host = useRef<HTMLSpanElement>(null);
  const character = useRef<Character>(null);
  useLayoutEffect(() => {
    if (!host.current) return;
    const made = new Character(host.current, id, from);
    character.current = made;
    // The figure itself lets the pointer through, as all pictures do.
    const avatar = host.current.parentElement;
    const ignore = avatar ? answer(avatar, made.life) : undefined;
    return () => {
      ignore?.();
      character.current = null;
      made.remove();
    };
  }, [id, from]);
  useLayoutEffect(() => {
    let wanted = true;
    const onRest = () => {
      const image = still?.current;
      // Tests have no pictures to decode.
      if (!image || !("decode" in image)) {
        onStill();
        return;
      }
      void decoded(image).then(() => {
        if (wanted) onStill();
      });
    };
    character.current?.show(words, detail, mood, still && onRest);
    return () => {
      wanted = false;
    };
  }, [id, from, words, detail, mood, still, onStill]);
  return (
    <span
      ref={host}
      data-figure={words}
      data-mood={mood}
      className="pointer-events-none relative block h-full w-full"
    />
  );
}
