import { t, type PlainKey } from "../../i18n";

/** What a preview left out or could not read, as the key of its text. */
export type ImportWarning = {
  /** The file it is about, if it is about just one. */
  readonly source?: string;
} & (
  | { readonly key: PlainKey }
  | { readonly key: "bots.warning.journal"; readonly file: string }
  | {
      readonly key:
        | "bots.warning.largeHistories"
        | "bots.warning.largeDocuments"
        | "bots.warning.otherFiles";
      readonly count: number;
    }
);

function reason(warning: ImportWarning): string {
  if ("file" in warning) return t(warning.key, { file: warning.file });
  if ("count" in warning) return t(warning.key, { count: warning.count });
  return t(warning.key);
}

export function warningText(warning: ImportWarning): string {
  const text = reason(warning);
  return warning.source === undefined ? text : `${warning.source}: ${text}`;
}
