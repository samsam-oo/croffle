import { createContext } from "react";

/** How many folders a row lies in. */
export const Depth = createContext(0);

/** Room before and after the rows by how many folders they lie in, up to 8. */
const ROWS = [
  "nest-rows-1",
  "nest-rows-2",
  "nest-rows-3",
  "nest-rows-4",
  "nest-rows-5",
  "nest-rows-6",
  "nest-rows-7",
  "nest-rows-8",
] as const;

/** The class of the rows `depth` folders deep. */
export function nestedRows(depth: number) {
  return ROWS[Math.min(depth, ROWS.length) - 1];
}
