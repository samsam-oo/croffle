/**
 * Node scope bits of the engine (ADR 0017): shell 1, files 2, screen 4,
 * browser 8.
 */
export const SHELL = 1;
export const FILES = 2;
export const SCREEN = 4;
export const BROWSER = 8;
/** What an approval starts with; Browser is only ever chosen by the user. */
export const DEFAULT_SCOPES = SHELL | FILES | SCREEN;

export const SCOPES = [
  { bit: SHELL, label: "Shell" },
  { bit: FILES, label: "Files" },
  { bit: SCREEN, label: "Screen" },
  { bit: BROWSER, label: "Browser" },
] as const;
