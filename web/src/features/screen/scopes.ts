/** Node scope bits of the engine (ADR 0017): shell 1, files 2, screen 4. */
export const SHELL = 1;
export const FILES = 2;
export const SCREEN = 4;
export const ALL_SCOPES = SHELL | FILES | SCREEN;

export const SCOPES = [
  { bit: SHELL, label: "Shell" },
  { bit: FILES, label: "Files" },
  { bit: SCREEN, label: "Screen" },
] as const;

/** Readable list of the scopes in `scopes`, for example "Shell, Screen". */
export function scopeNames(scopes: number): string {
  const names = SCOPES.filter(({ bit }) => (scopes & bit) !== 0).map(
    ({ label }) => label,
  );
  return names.length === 0 ? "None" : names.join(", ");
}
