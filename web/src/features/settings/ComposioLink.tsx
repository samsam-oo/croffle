import { invoke, isTauri } from "@tauri-apps/api/core";
import { ExternalLink } from "lucide-react";
import { useId, useState } from "react";

import { Button, buttonVariants, cn, Textarea } from "../../ui";
import { Problem } from "./Problem";

interface Props {
  /** One of the two key pages, or the page of a running sign-in. */
  readonly url: string;
  readonly label: string;
  /** The one action of its step: large, and focused when it appears. */
  readonly primary?: boolean;
}

function look(primary: boolean) {
  return primary
    ? ({ variant: "default", size: "md" } as const)
    : ({ variant: "outline", size: "sm" } as const);
}

function focus(element: HTMLElement | null) {
  element?.focus();
}

/**
 * A page of Composio's, only ever opened by a click: a link to a new tab in a
 * browser, and a button for the system's web browser in the app window, which
 * shows no page but the engine's.
 */
export function ComposioLink(props: Props) {
  return isTauri() ? <AppLink {...props} /> : <TabLink {...props} />;
}

function TabLink({ url, label, primary = false }: Props) {
  return (
    <a
      ref={primary ? focus : undefined}
      href={url}
      target="_blank"
      rel="noopener noreferrer"
      referrerPolicy="no-referrer"
      className={cn(
        buttonVariants(look(primary)),
        primary ? "self-stretch" : "self-start",
      )}
    >
      <ExternalLink aria-hidden="true" className="size-4" />
      {label}
    </a>
  );
}

/**
 * Asks the app shell to open the page; the shell checks the address again.
 * Older shells cannot, and an opener may report success with nothing opened,
 * so after a click the address can be shown to open it by hand. Until then it
 * is not on the page, and it is never copied or logged.
 */
function AppLink({ url, label, primary = false }: Props) {
  const hintId = useId();
  const linkId = useId();
  const [outcome, setOutcome] = useState<"opening" | "sent" | "failed" | null>(
    null,
  );
  const [shown, setShown] = useState(false);

  const open = () => {
    if (outcome === "opening") return;
    setOutcome("opening");
    invoke("open_composio", { url }).then(
      () => {
        setOutcome("sent");
      },
      () => {
        setOutcome("failed");
      },
    );
  };

  return (
    <div className="flex flex-col items-start gap-1">
      <Button
        {...look(primary)}
        ref={primary ? focus : undefined}
        aria-describedby={hintId}
        onClick={open}
        className={cn(primary && "self-stretch")}
      >
        <ExternalLink aria-hidden="true" className="size-4" />
        {label}
      </Button>
      <p id={hintId} role="status" className="text-xs text-muted-foreground">
        {outcome === "sent"
          ? "Sent to your web browser. If nothing opened, show the link and open it there yourself."
          : `Opens ${new URL(url).host} in your web browser.`}
      </p>
      <Problem>
        {outcome === "failed"
          ? "This app could not open your web browser. Show the link and open it there yourself."
          : null}
      </Problem>
      {shown ? (
        <>
          <label
            htmlFor={linkId}
            className="text-xs font-medium text-muted-foreground"
          >
            {`Link: ${label}`}
          </label>
          {/* Not an input: Enter would submit the key form around it. */}
          <Textarea
            id={linkId}
            readOnly
            value={url}
            data-sensitive=""
            autoComplete="off"
            spellCheck={false}
            autoFocus
            onFocus={(event) => {
              event.currentTarget.select();
            }}
            onClick={(event) => {
              event.currentTarget.select();
            }}
          />
        </>
      ) : outcome === null ? null : (
        <Button
          variant="secondary"
          size="sm"
          aria-label={`Show link: ${label}`}
          onClick={() => {
            setShown(true);
          }}
        >
          Show link
        </Button>
      )}
    </div>
  );
}
