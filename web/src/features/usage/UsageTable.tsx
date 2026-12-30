import type { ReactNode } from "react";

import { t } from "../../i18n";
import { SettingsGroup, SettingsSection } from "../../ui";
import type { Sums } from "./api";
import { costWords, exactWords, tokenWords } from "./words";

export interface UsageRow {
  readonly key: string;
  readonly name: string;
  /** Beside the name. */
  readonly badge?: ReactNode;
  /** Below the name. */
  readonly detail?: string | undefined;
  readonly sums: Sums;
  /** Calls within runs that other rows count. */
  readonly side?: boolean;
}

const COLUMNS = [
  "usage.cost",
  "usage.runs",
  "usage.input",
  "usage.cacheWrite",
  "usage.cacheRead",
  "usage.output",
] as const;
const COUNTS = ["input", "cache_write", "cache_read", "output"] as const;

/** Shown short, with the exact number on hover and for screen readers. */
export function Tokens({ value }: { readonly value: number | null }) {
  const short = tokenWords(value);
  const exact = exactWords(value);
  if (short === exact) return short;
  return (
    <span title={exact}>
      <span aria-hidden="true">{short}</span>
      <span className="sr-only">{exact}</span>
    </span>
  );
}

/** One way to divide the usage. On a phone its numbers scroll sideways. */
export function UsageTable({
  title,
  of,
  rows,
}: {
  readonly title: string;
  /** What a row is. */
  readonly of: string;
  readonly rows: readonly UsageRow[];
}) {
  return (
    <SettingsSection title={title}>
      <SettingsGroup>
        <div
          role="group"
          aria-label={title}
          tabIndex={0}
          className="
            usage-scroll rounded-xl
            focus-visible:outline-2 focus-visible:outline-ring
          "
        >
          <table className="w-full text-right text-sm break-keep tabular-nums">
            <thead className="text-muted-foreground">
              <tr>
                <th
                  scope="col"
                  className="
                    sticky left-0 z-base usage-name bg-surface-raised px-3 py-2
                    text-left align-bottom font-normal
                  "
                >
                  {of}
                </th>
                {COLUMNS.map((column) => (
                  <th
                    key={column}
                    scope="col"
                    className="
                      px-2 py-2 align-bottom font-normal
                      last:pr-3
                    "
                  >
                    {t(column)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map(({ key, name, badge, detail, sums, side = false }) => (
                <tr key={key}>
                  <th
                    scope="row"
                    className="
                      sticky left-0 z-base usage-name bg-surface-raised px-3
                      py-2 text-left align-top font-medium
                    "
                  >
                    <span className="wrap-break-word">{name}</span>
                    {badge === undefined ? null : <> {badge}</>}
                    {detail === undefined ? null : (
                      <span
                        className="
                          block text-xs font-normal text-muted-foreground
                        "
                      >
                        {detail}
                      </span>
                    )}
                  </th>
                  <td className="px-2 py-2 align-top whitespace-nowrap">
                    {costWords(sums)}
                  </td>
                  <td className="px-2 py-2 align-top whitespace-nowrap">
                    {side ? (
                      <>
                        <span aria-hidden="true">–</span>
                        <span className="sr-only">
                          {t("usage.kind.side.runs")}
                        </span>
                      </>
                    ) : (
                      <Tokens value={sums.runs} />
                    )}
                  </td>
                  {COUNTS.map((count) => (
                    <td
                      key={count}
                      className="
                        px-2 py-2 align-top whitespace-nowrap
                        last:pr-3
                      "
                    >
                      <Tokens value={sums[count]} />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}
