import { useId, useLayoutEffect, useRef } from "react";

import type { Detail } from "./body";
import { Character } from "./character";
import type { Mood } from "./mood";

/** The figure of `words` (see figureWords) alive: it moves, blinks and changes its face with the mood. */
export function LiveFigure({
  words,
  detail,
  mood,
}: {
  readonly words: string;
  readonly detail: Detail;
  readonly mood: Mood;
}) {
  const id = useId();
  const host = useRef<HTMLSpanElement>(null);
  const character = useRef<Character>(null);
  useLayoutEffect(() => {
    if (!host.current) return;
    const made = new Character(host.current, id);
    character.current = made;
    return () => {
      character.current = null;
      made.remove();
    };
  }, [id]);
  useLayoutEffect(() => {
    character.current?.show(words, detail, mood);
  }, [id, words, detail, mood]);
  return (
    <span
      ref={host}
      data-figure={words}
      data-mood={mood}
      className="pointer-events-none relative block h-full w-full"
    />
  );
}
