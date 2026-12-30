import {
  Blocks,
  ChevronRight,
  Ellipsis,
  Server,
  SquareTerminal,
  type LucideIcon,
} from "lucide-react";
import {
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useState,
  type Ref,
} from "react";

import { t, type PlainKey } from "../../i18n";
import { Button, cn } from "../../ui";
import { useFloatingList } from "../ai/floatingList";

/** A server the engine calls, one a node calls, or a connected app. */
const KIND_ICONS = {
  server: Server,
  node: SquareTerminal,
  app: Blocks,
} as const;

/**
 * One MCP server at any width, or on a phone one connected account, as a
 * single button that opens the rest in a dialog: a symbol, the name, and
 * one line under it, which is the problem while there is one. Long texts are
 * cut here; the button's accessible name has all of it in full.
 */
export function ConnectionRow({
  ref,
  kind,
  name,
  detail,
  shortDetail = detail,
  access,
  status,
  signedIn = false,
  warning,
  onOpen,
}: {
  readonly ref?: Ref<HTMLButtonElement>;
  readonly kind: keyof typeof KIND_ICONS;
  readonly name: string;
  /** What tells it apart, such as its address or whose account it is. */
  readonly detail: string;
  /** What to show of `detail`, without what every row repeats. */
  readonly shortDetail?: string;
  /** Who may use it, in short. */
  readonly access: string;
  readonly status: string | null;
  /** `status` tells of a working sign-in, which gets a green dot. */
  readonly signedIn?: boolean;
  /** What needs attention. */
  readonly warning: string | null;
  readonly onOpen: () => void;
}) {
  const Icon = KIND_ICONS[kind];
  return (
    <Button
      ref={ref}
      variant="ghost"
      aria-haspopup="dialog"
      aria-label={[name, detail, access, status, warning]
        .filter((part) => part !== null)
        .join(", ")}
      onClick={onOpen}
      className="
        w-full min-w-0 justify-start gap-3 rounded-xl px-3 py-2 text-left
        font-normal whitespace-normal text-foreground
      "
    >
      <span
        aria-hidden="true"
        className="
          flex h-8 w-8 shrink-0 items-center justify-center rounded-md
          bg-secondary text-muted-foreground
        "
      >
        <Icon className="size-4" />
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="flex min-w-0 items-baseline gap-2">
          <span className="min-w-0 flex-1 truncate text-base font-medium">
            {name}
          </span>
          <span
            className="
              max-w-2/5 shrink-0 truncate text-xs text-muted-foreground
            "
          >
            {access}
          </span>
        </span>
        <span
          className="
            flex min-w-0 items-baseline gap-2 text-xs text-muted-foreground
          "
        >
          {warning === null ? (
            <span className="min-w-0 flex-1 truncate">{shortDetail}</span>
          ) : (
            <span
              className="
                line-clamp-2 min-w-0 flex-1 wrap-break-word text-warning
              "
            >
              {warning}
            </span>
          )}
          {status === null ? null : (
            <span className="flex max-w-1/2 shrink-0 items-center gap-1">
              {signedIn ? (
                <span className="h-2 w-2 shrink-0 rounded-full bg-success" />
              ) : null}
              <span className="min-w-0 truncate">{status}</span>
            </span>
          )}
        </span>
      </span>
      <ChevronRight
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
    </Button>
  );
}

const SECTION_LABELS = {
  signin: "mcp.section.signIn",
  edit: "mcp.section.edit",
} as const satisfies Readonly<Record<string, PlainKey>>;

/**
 * Switches the dialog of a connection between its bots and `others`. Plain
 * text with a mark under the chosen one, so it does not read as one more
 * setting above the choice of bots.
 */
export function ConnectionSections<T extends keyof typeof SECTION_LABELS>({
  active,
  others,
  onChange,
}: {
  readonly active: "access" | T;
  readonly others: readonly T[];
  readonly onChange: (view: "access" | T) => void;
}) {
  const sections: readonly {
    readonly view: "access" | T;
    readonly label: PlainKey;
  }[] = [
    { view: "access", label: "mcp.access.title" },
    ...others.map((view) => ({ view, label: SECTION_LABELS[view] })),
  ];
  return (
    // Each is wide enough for its bold label, so none moves.
    <div
      role="group"
      aria-label={t("mcp.sections")}
      className="-ml-3 flex shrink-0"
    >
      {sections.map(({ view, label }) => {
        const selected = view === active;
        return (
          <Button
            key={view}
            variant="ghost"
            size="sm"
            aria-pressed={selected}
            onClick={() => {
              onChange(view);
            }}
            className="
              relative min-w-24 text-base
              aria-pressed:bg-transparent aria-pressed:font-semibold
              aria-pressed:text-foreground
              aria-pressed:hover:bg-muted aria-pressed:hover:text-foreground
              aria-pressed:active:bg-secondary
            "
          >
            {t(label)}
            {selected ? (
              <span
                aria-hidden="true"
                className="
                  absolute inset-x-0 bottom-1 mx-auto h-0.5 w-5 rounded-full
                  bg-foreground
                "
              />
            ) : null}
          </Button>
        );
      })}
    </div>
  );
}

export interface ConnectionAction {
  /** Visible text, such as "Remove". */
  readonly label: string;
  /** Accessible name, which says of what: "Remove Docs". */
  readonly name: string;
  readonly icon: LucideIcon;
  readonly disabled?: boolean;
  /** Asks first; nothing here confirms. */
  readonly onSelect: () => void;
}

/**
 * The removal of a connection behind a More button, for the `action` of its
 * dialog. Choosing returns the focus to the button and closes the menu
 * before the action runs. Escape and a press outside close the menu alone:
 * while it is open a layer over the whole screen, part of the dialog, takes
 * that press, so it neither closes the dialog nor hits a control.
 */
export function ConnectionActions({
  ref,
  actions,
}: {
  /** The More button. */
  readonly ref?: Ref<HTMLButtonElement | null>;
  readonly actions: readonly ConnectionAction[];
}) {
  const menuId = useId();
  const [open, setOpen] = useState(false);
  const { root, trigger, list, close, onKeyDown, onBlur } =
    useFloatingList<HTMLDivElement>(open, setOpen);

  useImperativeHandle<HTMLButtonElement | null, HTMLButtonElement | null>(
    ref,
    () => trigger.current,
    [trigger],
  );

  useLayoutEffect(() => {
    if (open) {
      list.current
        ?.querySelector<HTMLElement>("button:not(:disabled)")
        ?.focus({ preventScroll: true });
    }
  }, [open, list]);

  return (
    <div
      ref={root}
      data-settings-escape={open ? "" : undefined}
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      className={cn("relative flex", open && "z-overlay")}
    >
      {open ? (
        <div
          aria-hidden="true"
          className="fixed inset-0"
          // Keeps the focus in the menu, whose loss would close it before
          // the click and let that through.
          onMouseDown={(event) => {
            event.preventDefault();
          }}
          onClick={close}
        />
      ) : null}
      <Button
        ref={trigger}
        variant="ghost"
        size="icon"
        aria-label={t("mcp.moreActions")}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        onClick={() => {
          if (open) close();
          else setOpen(true);
        }}
        className="relative"
      >
        <Ellipsis aria-hidden="true" className="size-4" />
      </Button>
      {open ? (
        <div
          ref={list}
          id={menuId}
          role="menu"
          aria-label={t("mcp.moreActions")}
          className="
            absolute top-8 right-0 flex w-max animate-pop-in flex-col rounded-xl
            bg-popover p-1 shadow-md
            pointer-coarse:top-12
          "
        >
          {actions.map(({ label, name, icon: Icon, disabled, onSelect }) => (
            <Button
              key={name}
              role="menuitem"
              tabIndex={-1}
              variant="ghost"
              size="sm"
              aria-label={name}
              disabled={disabled}
              onClick={() => {
                trigger.current?.focus({ preventScroll: true });
                setOpen(false);
                onSelect();
              }}
              className="
                justify-start gap-2 text-sm text-destructive
                hover:text-destructive
                active:text-destructive
              "
            >
              <Icon aria-hidden="true" className="size-4" />
              {label}
            </Button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
