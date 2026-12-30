import { useId, useLayoutEffect, useRef, type RefObject } from "react";

import type { Detail } from "./body";
import { Character } from "./character";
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
    return () => {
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
