import type { ReactNode } from "react";

import { t } from "../../i18n";
import { Button, cn } from "../../ui";

export interface Tab<T extends string> {
  readonly id: T;
  readonly label: string;
  /** Marks a tab that holds a change that was not saved. */
  readonly unsaved?: boolean | undefined;
}

/** The DOM ID of a tab, to move the focus to it. */
export function tabId(base: string, id: string): string {
  return `${base}-tab-${id}`;
}

/**
 * The parts of one channel or bot as a segmented bar of tabs. Arrow keys,
 * Home, and End move and choose at once; only the chosen tab takes Tab. On a
 * phone each tab is as wide as its label needs, elsewhere all are the same.
 */
export function ChannelTabs<T extends string>({
  base,
  label,
  tabs,
  active,
  wraps = false,
  onChange,
}: {
  /** Leads the DOM IDs of the tabs and their panels. */
  readonly base: string;
  readonly label: string;
  readonly tabs: readonly Tab<T>[];
  readonly active: T;
  /** Many tabs: no label is cut, and those without room take another row. */
  readonly wraps?: boolean;
  readonly onChange: (id: T) => void;
}) {
  const at = tabs.findIndex(({ id }) => id === active);
  return (
    <div
      role="tablist"
      aria-label={label}
      onKeyDown={(event) => {
        const last = tabs.length - 1;
        let next: number;
        switch (event.key) {
          case "ArrowRight":
            next = at === last ? 0 : at + 1;
            break;
          case "ArrowLeft":
            next = at === 0 ? last : at - 1;
            break;
          case "Home":
            next = 0;
            break;
          case "End":
            next = last;
            break;
          default:
            return;
        }
        const tab = tabs[next];
        if (tab === undefined) return;
        event.preventDefault();
        onChange(tab.id);
        document.getElementById(tabId(base, tab.id))?.focus();
      }}
      className={cn(
        `
          inline-flex max-w-full gap-0.5 rounded-full bg-input p-1
          max-sm:w-full
        `,
        wraps && "flex-wrap",
      )}
    >
      {tabs.map(({ id, label: name, unsaved = false }) => {
        const selected = id === active;
        return (
          <Button
            key={id}
            id={tabId(base, id)}
            role="tab"
            aria-selected={selected}
            aria-controls={`${base}-panel-${id}`}
            tabIndex={selected ? 0 : -1}
            variant="ghost"
            size="sm"
            onClick={() => {
              onChange(id);
            }}
            className={cn(
              `flex-auto rounded-full px-4 text-sm`,
              !wraps && "min-w-0",
              selected &&
                `
                  bg-surface-raised font-semibold text-foreground shadow-sm
                  hover:bg-surface-raised
                `,
            )}
          >
            {unsaved ? (
              <>
                <span className="relative">
                  {name}
                  <span className="sr-only">{t("channels.tab.unsaved")}</span>
                </span>
                <span
                  aria-hidden="true"
                  className="h-2 w-2 shrink-0 rounded-full bg-destructive"
                />
              </>
            ) : (
              name
            )}
          </Button>
        );
      })}
    </div>
  );
}

/**
 * What a tab shows. It stays mounted while another is chosen, so text not
 * sent yet and a request that runs are kept.
 */
export function ChannelPanel({
  base,
  id,
  active,
  children,
}: {
  readonly base: string;
  readonly id: string;
  readonly active: boolean;
  readonly children: ReactNode;
}) {
  return (
    <div
      role="tabpanel"
      id={`${base}-panel-${id}`}
      aria-labelledby={tabId(base, id)}
      hidden={!active}
      className="flex min-w-0 flex-col gap-6"
    >
      {children}
    </div>
  );
}
