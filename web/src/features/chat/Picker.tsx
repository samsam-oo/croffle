import { Check, SearchIcon, XIcon } from "lucide-react";
import {
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { selectionFeedback } from "../../haptics";
import {
  Badge,
  BottomSheetContent,
  Button,
  cn,
  composes,
  DialogContent,
  DialogDescription,
  DialogTitle,
  Input,
  type DialogContentProps,
} from "../../ui";
import { moveInList } from "../ai/floatingList";
import { PlainText } from "./PlainText";

export function PickerChoice({
  label,
  avatar,
  owner,
  lead,
  removesBots,
  checked,
  disabled,
  onSelect,
}: {
  readonly label: string;
  readonly avatar: ReactNode;
  readonly owner?: string;
  /** False reserves the same space as true; omit for rows without that role. */
  readonly lead?: boolean;
  readonly removesBots?: boolean | undefined;
  readonly checked: boolean;
  readonly disabled: boolean;
  readonly onSelect: () => void;
}) {
  const noteId = useId();
  return (
    <li className="flex">
      <Button
        variant="ghost"
        className="
          min-w-0 flex-1 justify-start gap-3 px-2 py-1 text-left text-lg
          font-normal text-foreground
          aria-checked:bg-muted aria-checked:text-foreground
          aria-checked:hover:bg-secondary aria-checked:hover:text-foreground
          aria-checked:active:bg-secondary
        "
        role="checkbox"
        aria-checked={checked}
        aria-describedby={lead || removesBots ? noteId : undefined}
        title={label}
        disabled={disabled}
        onClick={() => {
          onSelect();
          selectionFeedback();
        }}
      >
        <span className="shrink-0 py-1">{avatar}</span>
        <span className="flex min-w-0 flex-1 flex-col">
          <bdi className="font-medium wrap-anywhere whitespace-normal">
            <PlainText text={label} strict />
          </bdi>{" "}
          {owner ? <span className="sr-only">({owner})</span> : null}
          {owner ? (
            <span
              aria-hidden="true"
              className="
                text-base wrap-anywhere whitespace-normal text-muted-foreground
              "
            >
              {owner}
            </span>
          ) : null}
        </span>
        {lead !== undefined ? (
          <span aria-hidden="true" className="w-12 shrink-0 text-right">
            {lead ? (
              <Badge id={noteId} variant="secondary">
                Lead
              </Badge>
            ) : null}
          </span>
        ) : removesBots !== undefined ? (
          <span
            id={noteId}
            aria-hidden="true"
            className="
              w-20 shrink-0 text-right text-xs whitespace-normal
              text-muted-foreground
            "
          >
            {removesBots ? "Removes their bots too" : null}
          </span>
        ) : null}
        <span
          aria-hidden="true"
          className={cn(
            "flex size-5 shrink-0 items-center justify-center rounded-sm border",
            checked
              ? "border-primary bg-primary text-primary-foreground"
              : "border-muted-foreground/60",
          )}
        >
          {checked ? <Check className="size-4" /> : null}
        </span>
      </Button>
    </li>
  );
}

interface PickerSearch {
  readonly list: RefObject<HTMLDivElement | null>;
  readonly search: RefObject<HTMLInputElement | null>;
  readonly query: string;
  readonly hasSelection: boolean;
  readonly selectedOnly: boolean;
  readonly searchFor: (value: string | null) => void;
  readonly continueSearch: () => void;
}

export function usePickerSearch(
  wide: boolean,
  selectionCount: number,
): PickerSearch {
  const list = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  // null shows every pick. Typing always searches the entire roster.
  const [filter, setFilter] = useState<string | null>("");
  const query = filter ?? "";
  const selectedOnly = filter === null;
  const hasSelection = selectionCount > 0;
  if (selectedOnly && !hasSelection) setFilter("");
  const searchFor = (value: string | null) => {
    setFilter(value);
    if (list.current) list.current.scrollTop = 0;
  };
  const continueSearch = () => {
    // Browsing without a query shouldn't raise the phone keyboard.
    if (wide || query !== "") search.current?.focus({ preventScroll: true });
    if (query !== "") searchFor("");
  };
  return {
    list,
    search,
    query,
    hasSelection,
    selectedOnly,
    searchFor,
    continueSearch,
  };
}

/** The results and the action area scroll together if the keyboard leaves
 * too little room for even one row. The roster, not the query, sizes the sheet. */
export function PickerFrame({
  title,
  count,
  description,
  group,
  navigation,
  wide,
  disabled,
  rowCount,
  canGroup,
  searchLabel,
  filter: {
    list,
    search,
    query,
    hasSelection,
    selectedOnly,
    searchFor,
    continueSearch,
  },
  onAddressKey,
  onBack,
  trigger,
  rows,
  children,
}: {
  readonly title: string;
  readonly count: ReactNode;
  readonly description?: ReactNode;
  readonly group: string;
  readonly navigation?: ReactNode;
  readonly wide: boolean;
  readonly disabled: boolean;
  readonly rowCount: number;
  readonly canGroup?: boolean;
  readonly searchLabel: string;
  readonly filter: PickerSearch;
  /** New chat supports addressing by keyboard; sharing requires explicit checks. */
  readonly onAddressKey?: (key: "Backspace" | "Enter") => void;
  readonly onBack: (() => void) | undefined;
  readonly trigger?: RefObject<HTMLButtonElement | null>;
  readonly rows: ReactNode;
  readonly children: ReactNode;
}) {
  const listId = useId();
  const composition = useRef({
    active: false,
    confirmed: false,
    endedAt: Number.NEGATIVE_INFINITY,
  });
  const inSearch = (event: KeyboardEvent<HTMLInputElement>) => {
    const ime = composition.current;
    const confirming = event.timeStamp - ime.endedAt < 100;
    ime.endedAt = Number.NEGATIVE_INFINITY;
    if (ime.active || composes(event.nativeEvent)) {
      ime.confirmed = event.key === "Enter";
      return;
    }
    if (event.key === "Backspace" && query === "" && onAddressKey) {
      if (event.repeat) return;
      event.preventDefault();
      onAddressKey("Backspace");
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (!event.repeat && !confirming && query.trim() !== "") {
        onAddressKey?.("Enter");
      }
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      moveInList(event, list.current);
    }
  };
  const panel = (
    <div
      role="group"
      aria-label={group}
      className="
        flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain
      "
    >
      <header
        className={cn(
          "flex shrink-0 items-center",
          wide || onBack
            ? `
              gap-2 px-4 py-3
              phone-stage:py-2
              recipient-short:py-1
            `
            : "pane-header",
        )}
      >
        {onBack ? (
          <div
            className="
              min-w-0 wrap-anywhere
              lg:pr-10
              recipient-short:flex recipient-short:min-h-10
              recipient-short:flex-wrap recipient-short:items-center
              recipient-short:gap-x-2
              recipient-short:max-lg:min-h-6
            "
          >
            <DialogTitle className="text-xl">{title}</DialogTitle>
            {description ? (
              <p className="text-base text-muted-foreground">{count}</p>
            ) : (
              <DialogDescription className="text-base">
                {count}
              </DialogDescription>
            )}
          </div>
        ) : (
          <>
            {wide ? null : navigation}
            <div>
              <h2
                className="
                  text-lg font-semibold
                  lg:text-xl
                "
              >
                {title}
              </h2>
              <p className="text-base text-muted-foreground">{count}</p>
            </div>
          </>
        )}
      </header>
      <div
        className="
          mx-4 mb-2 flex shrink-0 items-center gap-2
          recipient-short:mb-1
        "
      >
        <div className="relative flex min-w-0 flex-1 items-center">
          <SearchIcon
            aria-hidden="true"
            className="
              pointer-events-none absolute left-3 size-4 text-muted-foreground
            "
          />
          <Input
            ref={search}
            type="search"
            aria-label={searchLabel}
            aria-controls={listId}
            placeholder={
              selectedOnly ? "Search all" : wide ? searchLabel : "Search"
            }
            autoComplete="off"
            spellCheck={false}
            disabled={disabled}
            value={query}
            onChange={(event) => {
              searchFor(event.target.value);
            }}
            onCompositionStart={() => {
              composition.current.active = true;
              composition.current.confirmed = false;
            }}
            onCompositionEnd={(event) => {
              const ime = composition.current;
              ime.active = false;
              // Safari may send the confirming Enter after compositionend.
              ime.endedAt = ime.confirmed
                ? Number.NEGATIVE_INFINITY
                : event.timeStamp;
            }}
            onKeyDown={inSearch}
            className="recipient-search px-10"
          />
          {query !== "" ? (
            <Button
              variant="ghost"
              size="icon"
              aria-label="Clear search"
              className="absolute right-1"
              disabled={disabled}
              onClick={continueSearch}
            >
              <XIcon aria-hidden="true" className="size-4" />
            </Button>
          ) : null}
        </div>
        <Button
          variant="secondary"
          className="px-3 text-base"
          aria-controls={listId}
          aria-pressed={selectedOnly}
          disabled={disabled || !hasSelection}
          onClick={() => {
            searchFor(selectedOnly ? "" : null);
          }}
        >
          Selected
        </Button>
      </div>
      <div
        id={listId}
        ref={list}
        onKeyDown={(event) => {
          moveInList(event, list.current);
        }}
        className={cn(
          `
            min-h-12 flex-1 overflow-y-auto px-2 py-1
            lg:overscroll-contain
            recipient-short:max-lg:py-0
          `,
          !description && "recipient-short:max-lg:min-h-8",
        )}
      >
        {rows}
      </div>
      {description ? (
        <DialogDescription
          className="
            shrink-0 px-4 py-2 text-base wrap-anywhere
            recipient-short:py-0
          "
        >
          {description}
        </DialogDescription>
      ) : null}
      {description ? (
        children
      ) : (
        <div className="flex recipient-actions shrink-0 flex-col justify-end">
          {children}
        </div>
      )}
    </div>
  );
  const escape = (event: globalThis.KeyboardEvent) => {
    if (disabled || composition.current.active || composes(event)) {
      event.preventDefault();
    } else if (query !== "") {
      event.preventDefault();
      continueSearch();
    }
  };
  if (!onBack) {
    return (
      <div
        className="
          recipient-panel mx-auto flex min-h-0 w-full flex-col safe-bottom
          max-lg:flex-1
        "
        data-group={canGroup ? true : undefined}
        onKeyDown={(event) => {
          if (event.key === "Escape") escape(event.nativeEvent);
        }}
      >
        {panel}
      </div>
    );
  }

  const content = {
    onOpenAutoFocus(event) {
      event.preventDefault();
      if (wide) search.current?.focus({ preventScroll: true });
      else if (event.currentTarget instanceof HTMLElement)
        event.currentTarget.focus({ preventScroll: true });
    },
    onCloseAutoFocus(event) {
      if (!trigger || trigger.current?.isConnected) {
        event.preventDefault();
        trigger?.current?.focus({ preventScroll: true });
      }
    },
    onEscapeKeyDown: escape,
    onInteractOutside(event) {
      if (disabled) event.preventDefault();
    },
  } satisfies DialogContentProps;
  const sizing = {
    "data-rows": rowCount <= 4 ? Math.max(1, rowCount) : undefined,
    "data-disclosure": description ? true : undefined,
    "data-group": canGroup ? true : undefined,
  };
  return wide ? (
    <DialogContent
      {...content}
      className="
        recipient-panel gap-0 overflow-hidden rounded-xl p-0 shadow-md
        lg:w-full
        xl:w-full
      "
      {...sizing}
    >
      {panel}
    </DialogContent>
  ) : (
    <BottomSheetContent
      {...content}
      className="
        recipient-panel detail-sheet-height safe-bottom
        focus:outline-none
      "
      {...sizing}
      aria-busy={disabled}
      onDismiss={onBack}
    >
      {panel}
    </BottomSheetContent>
  );
}
