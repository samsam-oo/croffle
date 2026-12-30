import { Globe, Lock, LockOpen } from "lucide-react";
import {
  type RefObject,
  type SubmitEvent,
  useId,
  useLayoutEffect,
  useState,
} from "react";

import { t } from "../../i18n";
import { cn, Input } from "../../ui";
import { useViewerLayout } from "../screen/ViewerFrame";
import { MAX_ADDRESS } from "./input";
import { shortAddress } from "./tabs";

/**
 * Where the page is, and in control where to go: the address without its
 * scheme until it has the focus, then all of it. What is entered is the
 * viewer's `draft`; null shows the page's own.
 */
export function AddressField({
  field,
  url,
  empty,
  held,
  draft,
  forNewTab,
  refused,
  onDraft,
  onSubmit,
}: {
  readonly field: RefObject<HTMLInputElement | null>;
  /** "" while there is none to show. */
  readonly url: string;
  /** The tab has no page yet, unlike a view without any picture. */
  readonly empty: boolean;
  readonly held: boolean;
  readonly draft: string | null;
  readonly forNewTab: boolean;
  /** The address entered is none that can be opened. */
  readonly refused: boolean;
  readonly onDraft: (draft: string) => void;
  readonly onSubmit: () => void;
}) {
  const errorId = useId();
  const phone = useViewerLayout() === "phone";
  const [focused, setFocused] = useState(false);
  const { text, secure } = shortAddress(url);
  const label = t(forNewTab ? "browser.addressForTab" : "browser.address");

  // Once the field shows the whole address.
  useLayoutEffect(() => {
    if (focused) {
      field.current?.select();
    }
  }, [focused, field]);

  return (
    <form
      noValidate
      className="relative flex min-w-0 flex-1 items-center"
      onSubmit={(event: SubmitEvent) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <span
        className="
          pointer-events-none absolute left-3 flex text-muted-foreground
        "
      >
        {draft !== null || secure === null ? (
          <Globe aria-hidden="true" className="size-4" />
        ) : secure ? (
          <Lock
            role="img"
            aria-label={t("browser.secure")}
            className="size-4"
          />
        ) : (
          <LockOpen
            role="img"
            aria-label={t("browser.insecure")}
            className="size-4 text-warning"
          />
        )}
      </span>
      <Input
        ref={field}
        compact={!phone}
        inputMode="url"
        enterKeyHint="go"
        autoComplete="off"
        autoCapitalize="none"
        autoCorrect="off"
        spellCheck={false}
        maxLength={MAX_ADDRESS}
        aria-label={label}
        aria-invalid={refused}
        aria-describedby={refused ? errorId : undefined}
        placeholder={
          forNewTab
            ? label
            : empty
              ? t(held ? "browser.enterAddress" : "browser.newTab")
              : undefined
        }
        readOnly={!held}
        className={cn(
          `
            rounded-full bg-background pr-3 pl-8 text-ellipsis
            hover:bg-background
            focus-visible:bg-background
          `,
          !held && "pointer-coarse:text-base",
        )}
        value={draft ?? (focused ? url : text)}
        onFocus={() => {
          setFocused(true);
        }}
        onBlur={() => {
          setFocused(false);
        }}
        onChange={(event) => {
          onDraft(event.target.value);
        }}
      />
      {refused ? (
        <p
          id={errorId}
          role="alert"
          className={cn(
            `
              absolute left-0 z-overlay w-max max-w-full rounded-lg bg-popover
              px-3 py-2 text-xs text-destructive shadow-md
            `,
            phone ? "bottom-12" : "top-10",
          )}
        >
          {t("browser.addressRefused")}
        </p>
      ) : null}
    </form>
  );
}
