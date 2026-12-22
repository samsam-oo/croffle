import type { ReactNode } from "react";

import { Button, cn } from "../../ui";

export interface Tab<T extends string> {
  readonly id: T;
  readonly label: string;
}

/** The DOM ID of a tab, to move the focus to it. */
export function tabId(base: string, id: string): string {
  return `${base}-tab-${id}`;
}

/**
 * The parts of one channel as a segmented bar of tabs. Arrow keys, Home, and
 * End move and choose at once; only the chosen tab takes Tab.
 */
export function ChannelTabs<T extends string>({
  base,
  label,
  tabs,
  active,
  onChange,
}: {
  /** Leads the DOM IDs of the tabs and their panels. */
  readonly base: string;
  readonly label: string;
  readonly tabs: readonly Tab<T>[];
  readonly active: T;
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
      className="flex gap-0.5 rounded-lg bg-input p-0.5"
    >
      {tabs.map(({ id, label: name }) => {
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
              "min-w-0 flex-1 px-2 text-sm",
              selected &&
                `
                  bg-surface-raised font-semibold text-foreground shadow-sm
                  hover:bg-surface-raised
                `,
            )}
          >
            {name}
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
      className="flex flex-col gap-5"
    >
      {children}
    </div>
  );
}
