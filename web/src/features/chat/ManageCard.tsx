import { isTauri } from "@tauri-apps/api/core";
import { Braces, ChevronRight, ExternalLink, Info, Plug } from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
  type RefObject,
  type SubmitEvent,
} from "react";

import { t, tx, useLocale, type PlainKey } from "../../i18n";
import { inviteLink, isLoopback, PAIR_COMMAND } from "../screen/invite";
import { secretsProblem } from "../settings/channels";
import { blankSecrets, CopyText, SecretFields } from "../settings/ChannelForms";
import { ComposioLink } from "../settings/ComposioLink";
import { HttpNote } from "../settings/HttpNote";
import { keyProblem } from "../settings/integrations";
import { Field } from "../settings/McpServerForm";
import { nativeMcp } from "../settings/nativeMcp";
import { Problem } from "../settings/Problem";
import {
  Button,
  buttonVariants,
  cn,
  DetailDialog,
  DialogExit,
  usePhoneLayout,
  type ButtonProps,
} from "../../ui";
import {
  ApprovalFrame,
  Caution,
  type ApprovalEngine,
  type ApprovalTone,
} from "./ApprovalFrame";
import { Disclosure } from "./Disclosure";
import {
  bodyKind,
  manageFault,
  manageText,
  prettyJson,
  type ManageOp,
} from "./manage";
import {
  manageFlow,
  type Follow,
  type ManageFlow,
  type ManageValues,
  type Review,
  type View,
} from "./manageFlow";
import { manageSummary, type Summary } from "./manageSummary";
import { PlainText } from "./PlainText";
import { reveal } from "./text";
import type { Item } from "./timeline";

type Approval = Extract<Item, { type: "approval" }>;

/** More lines than these may not show at once. */
const LONG_LINES = 8;

/** Enough of a server's ID to tell it from another one. */
const SHORT_ID = 8;

/** A one-time code a sign-in page shows. */
const PAGE_CODE = /^\S{1,512}$/u;

const SECRET_INPUT = {
  type: "password",
  autoComplete: "off",
  autoCapitalize: "none",
  autoCorrect: "off",
  spellCheck: false,
} as const;

/**
 * Settings of a request, by the names the user knows: in two columns, or on
 * a phone as running lines, so that long values take the whole width.
 */
function SummaryRows({ rows }: Pick<Summary, "rows">) {
  const phone = usePhoneLayout();
  return rows.length === 0 ? null : (
    <dl className="flex min-w-0 flex-col gap-1 text-sm">
      {rows.map(([name, value], index) => (
        <div
          // The rows never move, and two may share a name.
          key={index}
          className={cn(
            "min-w-0",
            phone ? "wrap-anywhere" : "flex items-baseline gap-3",
          )}
        >
          <dt
            className={cn(
              "text-muted-foreground",
              phone ? "inline" : "w-20 shrink-0",
            )}
          >
            {name}
            {phone ? <span aria-hidden="true">:</span> : null}
          </dt>{" "}
          <dd
            className={cn(
              "min-w-0 wrap-anywhere text-foreground",
              phone && "inline",
            )}
          >
            <PlainText text={value} strict />
          </dd>
        </div>
      ))}
    </dl>
  );
}

/**
 * The request exactly as it will run, hidden characters shown. It scrolls in
 * itself, or, `whole`, with what it is in.
 */
function ExactRequest({
  exact,
  whole = false,
}: {
  readonly exact: string;
  readonly whole?: boolean;
}) {
  const lines = exact.split("\n").length;
  return (
    <>
      {!whole && lines > LONG_LINES ? (
        <p>{t("chatManage.request.lines", { lines: String(lines) })}</p>
      ) : null}
      <pre
        // Focusable, so that the arrow keys scroll it too.
        tabIndex={0}
        role="region"
        aria-label={t("chatManage.request.exact")}
        className={cn(
          `
            rounded-lg bg-surface-sunken px-3 py-2 font-mono text-xs
            wrap-break-word whitespace-pre-wrap text-foreground
            focus-visible:outline-2 focus-visible:outline-offset-2
            focus-visible:outline-ring
          `,
          !whole && "exact-request overflow-y-auto",
        )}
      >
        <PlainText text={exact} strict />
      </pre>
    </>
  );
}

/**
 * On a phone, the button that opens the exact request in a drawer over the
 * chat, so that the card and its buttons stay where they are.
 */
function RequestDrawerButton({
  review: { request, exact, mcpServer },
  engine,
  card,
  settings = false,
  ...props
}: {
  readonly review: Review;
  readonly engine: ApprovalEngine;
  /** Takes the focus if the drawer goes away together with this button. */
  readonly card: RefObject<HTMLElement | null>;
  /** Also tells the settings in words, where the card does not. */
  readonly settings?: boolean;
} & Omit<ButtonProps, "ref" | "onClick">) {
  const [shown, setShown] = useState(false);
  const returnFocus = useRef<HTMLElement>(null);
  return (
    <>
      <Button
        {...props}
        ref={(button) => {
          returnFocus.current = button ?? card.current;
        }}
        aria-haspopup="dialog"
        aria-expanded={shown}
        onClick={() => {
          setShown(true);
        }}
      />
      <DialogExit>
        {shown ? (
          <DetailDialog
            size="drawer"
            title={t("chatManage.request.details")}
            description={t("chatManage.request.asReceived")}
            returnFocus={returnFocus}
            onClose={() => {
              setShown(false);
            }}
          >
            {mcpServer === null ? null : (
              <div className="flex min-w-0 flex-col gap-1 wrap-anywhere">
                <p className="text-sm font-medium text-foreground">
                  <ServerName>{mcpServer.name}</ServerName>
                </p>
                <ServerAddress>{mcpServer.url}</ServerAddress>
              </div>
            )}
            {settings ? (
              <SummaryRows
                rows={
                  (mcpServer === null
                    ? manageSummary(request, engine)
                    : signInSummary(request, engine)
                  ).rows
                }
              />
            ) : null}
            <ExactRequest exact={prettyJson(exact)} whole />
          </DetailDialog>
        ) : null}
      </DialogExit>
    </>
  );
}

/** Whether `text` has characters that only show as U+ codes. */
function hasHidden(text: string): boolean {
  return reveal(text, true).some((segment) => segment.hidden);
}

/**
 * The request in words the user knows, and exactly as it will run below a
 * line to open, or in a drawer on a phone. Once decided, it is all there.
 */
function RequestDetails({
  review,
  engine,
  card,
  deciding,
  attribution,
}: {
  readonly review: Review;
  readonly engine: ApprovalEngine;
  readonly card: RefObject<HTMLElement | null>;
  readonly deciding: boolean;
  readonly attribution?: string | undefined;
}) {
  const phone = usePhoneLayout();
  const exact = prettyJson(review.exact);
  const { rows, cautions } = manageSummary(review.request, engine);
  const icon = deciding ? (
    <Braces
      aria-hidden="true"
      className="size-4 shrink-0 text-muted-foreground"
    />
  ) : null;
  const summary = deciding ? (
    <span className="min-w-0 truncate font-medium text-foreground">
      {t("chatManage.request.exact")}
    </span>
  ) : (
    <span
      className="
        flex min-w-0 flex-1 items-center gap-3 pl-5 text-muted-foreground
      "
    >
      <span className="font-medium">{t("chatManage.request.title")}</span>
      {attribution === undefined ? null : (
        <span className="ml-auto min-w-0 text-xs wrap-anywhere">
          {attribution}
        </span>
      )}
    </span>
  );
  return (
    <>
      {deciding ? (
        <>
          <SummaryRows rows={rows} />
          {cautions.map((caution) => (
            <Caution key={caution}>{caution}</Caution>
          ))}
          {hasHidden(exact) ? (
            <Caution>{t("chatManage.hidden")}</Caution>
          ) : null}
        </>
      ) : null}
      {phone ? (
        <RequestDrawerButton
          review={review}
          engine={engine}
          card={card}
          settings={!deciding}
          variant="ghost"
          size="sm"
          aria-label={
            deciding
              ? undefined
              : attribution === undefined
                ? t("chatManage.request.details")
                : t("chatManage.request.detailsBy", { attribution })
          }
          className="
            w-full justify-start gap-2 rounded-xl text-left font-normal
            whitespace-normal
          "
        >
          {icon}
          {summary}
          <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
        </RequestDrawerButton>
      ) : (
        <Disclosure
          key={deciding ? "deciding" : "resolved"}
          icon={icon}
          summary={summary}
          title={t(
            deciding ? "chatManage.request.exact" : "chatManage.request.title",
          )}
        >
          <ExactRequest exact={exact} />
        </Disclosure>
      )}
    </>
  );
}

/** Whether this page denied the request, until the engine tells so. */
function useDenied(online: boolean) {
  const [denied, setDenied] = useState(false);
  const [seenOnline, setSeenOnline] = useState(online);
  // A denial sent before a reconnect may have been lost: allow it again.
  if (seenOnline !== online) {
    setSeenOnline(online);
    setDenied(false);
  }
  return [denied, setDenied] as const;
}

/** Why what the user entered for a request cannot be sent, or null. */
function entryProblem(
  field: "api_key" | "code",
  entered: string,
): string | null {
  return field === "api_key"
    ? keyProblem(entered)
    : PAGE_CODE.test(entered)
      ? null
      : t("chatManage.code.invalid");
}

/**
 * The credentials only the user can enter, and the decision. What is typed
 * stays in these fields until it is sent once with the approval.
 */
function DecisionForm({
  view,
  online,
  requested,
  onApprove,
  onDeny,
}: {
  readonly view: View;
  readonly online: boolean;
  readonly requested: string;
  readonly onApprove: (values: ManageValues) => void;
  readonly onDeny: () => void;
}) {
  const { step, review } = view;
  const fields = review?.fields ?? [];
  const provider = review?.provider ?? null;
  const [secrets, setSecrets] = useState(() =>
    blankSecrets(provider ?? "discord"),
  );
  const [secret, setSecret] = useState("");
  // Told at each render, for the language: what was refused is still there.
  const [secretsRefused, setSecretsRefused] = useState(false);
  const [refused, setRefused] = useState(false);
  const [denied, setDenied] = useDenied(online);
  const input = useRef<HTMLInputElement>(null);
  const busy = step === "sending" || denied;
  const single = fields.includes("api_key")
    ? "api_key"
    : fields.includes("code")
      ? "code"
      : null;

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (step !== "ready" || !online || busy) {
      return;
    }
    const values: ManageValues = {};
    if (provider !== null) {
      const wrong = secretsProblem(provider, secrets) !== null;
      setSecretsRefused(wrong);
      if (wrong) {
        return;
      }
      values.token = secrets.token;
      if (fields.includes("app_token")) {
        values.app_token = secrets.app_token;
      }
    }
    if (single !== null) {
      const entered = secret.trim();
      const wrong = entryProblem(single, entered) !== null;
      setRefused(wrong);
      if (wrong) {
        input.current?.focus();
        return;
      }
      values[single] = entered;
    }
    setSecret("");
    // A made-up signing secret was copied to its sender, so it stays.
    if (provider !== null && provider !== "incoming") {
      setSecrets(blankSecrets(provider));
    }
    onApprove(values);
  };

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-3">
      {provider === null ? null : (
        <SecretFields
          provider={provider}
          value={secrets}
          problem={secretsRefused ? secretsProblem(provider, secrets) : null}
          busy={busy}
          onChange={(value) => {
            setSecrets(value);
            setSecretsRefused(false);
          }}
        />
      )}
      {single === null ? null : (
        <>
          <HttpNote />
          <Field
            {...SECRET_INPUT}
            ref={input}
            label={t(
              single === "api_key"
                ? "chatManage.apiKey.label"
                : "chatManage.code.label",
            )}
            problem={refused ? entryProblem(single, secret.trim()) : null}
            value={secret}
            readOnly={busy}
            onChange={(event) => {
              setSecret(event.target.value);
              setRefused(false);
            }}
          />
        </>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <p className="mr-auto min-w-0 text-xs text-muted-foreground">
          {denied ? t("chatManage.decide.sent") : requested}
        </p>
        {/* The pair wraps as one, so Deny and Approve stay side by side. */}
        <div className="ml-auto flex shrink-0 gap-2">
          <Button
            variant="outline"
            disabled={busy || !online}
            onClick={() => {
              setDenied(true);
              onDeny();
            }}
          >
            {t("chatManage.decide.deny")}
          </Button>
          <Button type="submit" disabled={step !== "ready" || busy || !online}>
            {t(
              step === "sending"
                ? "chatManage.decide.approving"
                : "chatManage.decide.approve",
            )}
          </Button>
        </div>
      </div>
    </form>
  );
}

/** The MCP server a sign-in is for, by its name; it is untrusted text. */
function ServerName({ children }: { readonly children: string }) {
  return (
    <bdi>
      <PlainText text={children} strict />
    </bdi>
  );
}

/** A server's registered address, whole; it is untrusted text too. */
function ServerAddress({ children }: { readonly children: string }) {
  return (
    <span
      dir="ltr"
      className="font-mono text-xs wrap-anywhere text-muted-foreground"
    >
      <PlainText text={children} strict />
    </span>
  );
}

/** A sign-in's own settings; its server is told by name and address. */
function signInSummary(request: Review["request"], engine: ApprovalEngine) {
  const { id, ...body } = request.body ?? {};
  return { id, ...manageSummary({ ...request, body }, engine) };
}

function PlugIcon() {
  return (
    <Plug
      aria-hidden="true"
      className="size-5 shrink-0 text-muted-foreground"
    />
  );
}

/**
 * Which server a sign-in is for, by its registered address. The server's full
 * ID is only in the exact request.
 */
function SignInTarget({
  review: { request, exact, mcpServer },
  engine,
  origin,
}: {
  readonly review: Review;
  readonly engine: ApprovalEngine;
  /** Who asked, when it was not this device's own chat. */
  readonly origin: string | null;
}) {
  const phone = usePhoneLayout();
  const { id, rows, cautions } = signInSummary(request, engine);
  const seen = [prettyJson(exact), mcpServer?.name ?? "", mcpServer?.url ?? ""];
  return (
    <div
      className={cn(
        "flex min-w-0 flex-col gap-2",
        // On a phone it is below the title's line, and close to it.
        phone && "-mt-2",
      )}
    >
      <p className="text-xs wrap-anywhere text-muted-foreground">
        {mcpServer !== null ? (
          <ServerAddress>{mcpServer.url}</ServerAddress>
        ) : typeof id === "string" ? (
          tx("chatManage.signIn.unnamed", {
            id: (
              <span className="font-mono">
                <PlainText text={`${id.slice(0, SHORT_ID)}…`} strict />
              </span>
            ),
          })
        ) : null}
      </p>
      <SummaryRows rows={rows} />
      {origin === null ? null : (
        <p className="text-xs text-muted-foreground">{origin}</p>
      )}
      {cautions.map((caution) => (
        <Caution key={caution}>{caution}</Caution>
      ))}
      {seen.some(hasHidden) ? (
        <Caution>{t("chatManage.hidden")}</Caution>
      ) : null}
      <HttpNote />
    </div>
  );
}

/**
 * The decision on an MCP sign-in, with the exact request beside it. On a
 * phone the card's title has the button for that, and the two that decide
 * keep to one line, with short labels, so that Deny never moves.
 */
function SignInDecision({
  view: { step, review },
  online,
  onApprove,
  onDeny,
}: {
  readonly view: View;
  readonly online: boolean;
  readonly onApprove: () => void;
  readonly onDeny: () => void;
}) {
  const phone = usePhoneLayout();
  const [denied, setDenied] = useDenied(online);
  const [shown, setShown] = useState(false);
  const detailsId = useId();
  const busy = step === "sending" || denied;
  // An app from before native sign-ins could only use the approval up.
  const outdated = isTauri() && !nativeMcp();
  const approveName =
    step === "sending"
      ? t("chatManage.signIn.starting")
      : t("chatManage.signIn.approve");
  return (
    <>
      {outdated ? (
        <p className="text-sm text-foreground">
          {t("chatManage.signIn.outdated")}
        </p>
      ) : null}
      {denied ? (
        <p role="status" className="text-xs text-muted-foreground">
          {t("chatManage.decide.sent")}
        </p>
      ) : null}
      <div className="flex flex-wrap items-center gap-2">
        {review === null || phone ? null : (
          <Button
            variant="ghost"
            size="sm"
            aria-label={t("chatManage.request.details")}
            aria-expanded={shown}
            aria-controls={shown ? detailsId : undefined}
            // Its text, not its padding, lines up with the text above.
            className="-ml-3"
            onClick={() => {
              setShown(!shown);
            }}
          >
            {t("chatManage.request.detailsShort")}
            <ChevronRight
              aria-hidden="true"
              className={cn(
                "size-4 transition-transform duration-150 ease-standard",
                shown && "rotate-90",
              )}
            />
          </Button>
        )}
        {/* On a phone the pair fills the line, or one of its own. */}
        <div
          className="
            flex grow gap-2
            sm:ml-auto sm:grow-0
          "
        >
          <Button
            variant="outline"
            disabled={busy || !online}
            onClick={() => {
              setDenied(true);
              onDeny();
            }}
          >
            {t("chatManage.decide.deny")}
          </Button>
          {/* Named so while loading too, or Deny would move under a tap. */}
          <Button
            className="
              grow
              sm:grow-0
            "
            disabled={step !== "ready" || busy || !online || outdated}
            // A phone shows only the start of it.
            aria-label={phone ? approveName : undefined}
            onClick={onApprove}
          >
            {!phone
              ? approveName
              : step === "sending"
                ? t("chatManage.signIn.startingShort")
                : t("chatManage.decide.approve")}
          </Button>
        </div>
      </div>
      {shown && !phone && review !== null ? (
        <div
          id={detailsId}
          className="flex min-w-0 flex-col gap-2 text-xs text-muted-foreground"
        >
          <ExactRequest exact={prettyJson(review.exact)} />
        </div>
      ) : null}
    </>
  );
}

/** The code a Claude sign-in page shows, sent once. */
function PageCodeForm({ flow }: { readonly flow: ManageFlow }) {
  const [code, setCode] = useState("");
  const [refused, setRefused] = useState(false);
  return (
    <form
      noValidate
      className="flex flex-col items-start gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        const entered = code.trim();
        if (entryProblem("code", entered) !== null) {
          setRefused(true);
          return;
        }
        setCode("");
        void flow.submit(entered);
      }}
    >
      <HttpNote />
      <Field
        {...SECRET_INPUT}
        label={t("chatManage.code.label")}
        problem={refused ? entryProblem("code", code.trim()) : null}
        value={code}
        onChange={(event) => {
          setCode(event.target.value);
          setRefused(false);
        }}
      />
      <Button type="submit" size="sm">
        {t("chatManage.code.submit")}
      </Button>
    </form>
  );
}

function PageLink({
  url,
  children,
}: {
  readonly url: string;
  readonly children: string;
}) {
  return (
    <a
      href={url}
      target="_blank"
      rel="noopener noreferrer"
      referrerPolicy="no-referrer"
      className={cn(
        buttonVariants({ variant: "default" }),
        "max-w-full self-start wrap-anywhere whitespace-normal",
      )}
    >
      <ExternalLink aria-hidden="true" className="size-4 shrink-0" />
      <span className="min-w-0 wrap-anywhere">{children}</span>
    </a>
  );
}

function Hint({ children }: { readonly children: string }) {
  return <p className="text-xs text-muted-foreground">{children}</p>;
}

function FollowSteps({
  follow: { kind, url, code, token, pageCode },
  flow,
}: {
  readonly follow: Follow;
  readonly flow: ManageFlow;
}) {
  switch (kind) {
    case "login":
      return url === null && code === null ? null : (
        <>
          {code === null ? null : (
            <CopyText label={t("chatManage.follow.code")} value={code} />
          )}
          {url === null ? null : (
            <>
              <PageLink url={url}>{t("chatManage.follow.openPage")}</PageLink>
              <CopyText label={t("chatManage.follow.link")} value={url} />
            </>
          )}
          {pageCode ? <PageCodeForm flow={flow} /> : null}
        </>
      );
    case "mcp":
      // Without one, the app opened the page itself.
      return url === null ? null : (
        <PageLink url={url}>
          {t("chatManage.follow.continue", { host: new URL(url).host })}
        </PageLink>
      );
    case "app":
      return url === null ? null : (
        <>
          <ComposioLink
            url={url}
            label={t("chatManage.follow.continue", { host: new URL(url).host })}
          />
          <Hint>{t("chatManage.follow.tellBot")}</Hint>
        </>
      );
    case "node":
      return token === null ? null : (
        <>
          <Hint>{t("chatManage.follow.pair", { command: PAIR_COMMAND })}</Hint>
          <CopyText
            label={t("chatManage.follow.pairLink")}
            value={inviteLink(window.location.origin, token)}
          />
          {isLoopback(window.location.hostname) ? (
            <Caution>{t("chatManage.follow.loopback")}</Caution>
          ) : null}
        </>
      );
  }
}

function waitingStatus({ kind, url, code }: Follow): PlainKey {
  switch (kind) {
    case "login":
      return url === null && code === null
        ? "chatManage.wait.page"
        : "chatManage.wait.signIn";
    case "mcp":
      return url === null
        ? "chatManage.wait.inBrowser"
        : "chatManage.wait.fromHere";
    case "app":
      return "chatManage.wait.signIn";
    case "node":
      return "chatManage.wait.node";
  }
}

function followStatus(follow: Follow): PlainKey {
  const { kind, state } = follow;
  switch (state) {
    case "waiting":
      return waitingStatus(follow);
    case "verifying":
      return "chatManage.wait.code";
    case "done":
      return kind === "node"
        ? "chatManage.end.paired"
        : "chatManage.end.signedIn";
    case "failed":
      return "chatManage.end.failed";
    case "stopped":
      return kind === "login"
        ? "chatManage.end.cancelled"
        : "chatManage.end.hidden";
    case "expired":
      return "chatManage.end.expired";
  }
}

/** The end of an MCP sign-in as the card's title has it, and any next step. */
const MCP_ENDS: Partial<
  Record<Follow["state"], readonly [state: PlainKey, next: PlainKey | null]>
> = {
  done: ["chatManage.end.mcpSignedIn", null],
  stopped: ["chatManage.end.cancelled", null],
  expired: ["chatManage.end.mcpExpired", "chatManage.end.mcpAgain"],
};

/**
 * What only this device got back from the engine, and how it goes on. An MCP
 * sign-in, whose card tells its state already, takes one line for that.
 */
function FollowPanel({
  follow,
  flow,
  engine,
}: {
  readonly follow: Follow;
  readonly flow: ManageFlow;
  readonly engine: ApprovalEngine;
}) {
  const waiting = follow.state === "waiting";
  const mcp = follow.kind === "mcp";
  const end = mcp ? MCP_ENDS[follow.state] : undefined;
  const joined =
    follow.kind === "node" &&
    waiting &&
    engine.nodes.some(({ id }) => !follow.nodes.includes(id));
  useEffect(() => {
    if (joined) flow.paired();
  }, [joined, flow]);

  const steps = <FollowSteps follow={follow} flow={flow} />;
  const stop = (
    <Button
      variant="outline"
      size={mcp ? "md" : "sm"}
      className="self-start"
      onClick={() => {
        void flow.stop();
      }}
    >
      {t(
        follow.kind === "login" || mcp
          ? "chatManage.follow.cancel"
          : "chatManage.follow.hide",
      )}
    </Button>
  );
  return (
    <div
      role="group"
      aria-label={t("chatManage.follow.onlyHere")}
      data-sensitive=""
      className={cn(
        "flex min-w-0 flex-col gap-3",
        !mcp && "rounded-lg bg-surface-raised px-3 py-3",
      )}
    >
      {mcp && follow.problem !== null ? null : (
        <p
          role="status"
          className={cn("text-sm text-foreground", !mcp && "font-medium")}
        >
          {end === undefined ? (
            t(followStatus(follow))
          ) : (
            <>
              {/* The title shows it, but only this line is read out. */}
              <span className="sr-only">{t(end[0])}</span>{" "}
              {end[1] === null ? null : t(end[1])}
            </>
          )}
        </p>
      )}
      {waiting && !mcp ? steps : null}
      <Problem>{follow.problem}</Problem>
      {!waiting ? null : mcp ? (
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          {steps}
          {stop}
        </div>
      ) : (
        stop
      )}
    </div>
  );
}

/** Where a request stands, as the log and this device's own answer tell. */
function stateOf(
  { decision, outcome }: Approval,
  { step, problem, follow }: View,
  clipped: boolean,
  /** This page approved it, and no log will tell it how that went. */
  unlogged: boolean,
): { readonly title: PlainKey; readonly tone: ApprovalTone } {
  if (decision !== null && !decision.approve) {
    return decision.expired
      ? { title: "chatManage.state.expired", tone: "expired" }
      : { title: "chatManage.state.denied", tone: "refused" };
  }
  if (follow?.kind === "mcp") {
    switch (follow.state) {
      case "waiting":
      case "verifying":
        return { title: "chatManage.state.pending", tone: "quiet" };
      case "done":
        return { title: "chatManage.state.signedIn", tone: "approved" };
      case "failed":
        return { title: "chatManage.state.failed", tone: "refused" };
      case "expired":
        return { title: "chatManage.state.expired", tone: "expired" };
      case "stopped":
        return { title: "chatManage.state.cancelled", tone: "quiet" };
    }
  }
  const ran = step === "done";
  if (ran ? problem !== null : outcome?.kind === "error") {
    return { title: "chatManage.state.failed", tone: "refused" };
  }
  if (ran || outcome?.kind === "result") {
    return { title: "chatManage.state.done", tone: "approved" };
  }
  if (decision !== null) {
    return unlogged && (step === "ended" || step === "failed")
      ? { title: "chatManage.state.unconfirmed", tone: "refused" }
      : { title: "chatManage.state.running", tone: "quiet" };
  }
  return clipped
    ? { title: "chatManage.state.requested", tone: "quiet" }
    : { title: "chatManage.state.needed", tone: "waiting" };
}

/**
 * A bot's request to read or change croffle itself: what it does, exactly
 * what it asks, the credentials only the user may enter, the decision, and
 * whatever the engine answers to this device alone. It counts as done only
 * once the engine carried it out, never when it was merely approved.
 */
export function ManageCard({
  approval,
  op,
  engine,
  clipped,
  channelRequest = false,
}: {
  readonly approval: Approval;
  readonly op: ManageOp;
  readonly engine: ApprovalEngine;
  /** The request came from an external chat channel, not this device. */
  readonly channelRequest?: boolean;
  /** Its decision may lie past the loaded messages: it offers none. */
  readonly clipped: boolean;
}) {
  // Also for the texts of its flow, and where nothing above renders again.
  useLocale();
  const phone = usePhoneLayout();
  const card = useRef<HTMLElement>(null);
  const [flow] = useState(() =>
    manageFlow(engine.key, approval.approvalId, op),
  );
  const view = useSyncExternalStore(flow.subscribe, flow.snapshot);
  const { step, review, problem, note, follow } = view;
  const { decision, outcome } = approval;
  const online = engine.status === "online";
  const decides = online && engine.readOnly !== true;
  const open = decision === null && outcome === null && !clipped;
  // Read again after a reconnect: it may have ended meanwhile.
  useEffect(() => {
    if (open && online) flow.load();
  }, [open, online, flow]);

  const text = manageText(op, review?.request ?? null);
  // The engine keeps the outcomes of channel requests from devices.
  const { title, tone } = stateOf(
    approval,
    view,
    clipped,
    channelRequest && flow.approved,
  );
  const deciding = open && step !== "done";
  const resolved = !deciding;
  const starts =
    op === "change_mcp_oauth" &&
    review !== null &&
    bodyKind(review.request) === "start";
  // Until it is read, a change of a sign-in is most likely a new one.
  const signIn =
    deciding && (starts || (op === "change_mcp_oauth" && review === null));
  const server = review?.mcpServer ?? null;
  const task =
    clipped || !starts
      ? text.label
      : server === null
        ? t("chatManage.signIn.mcp")
        : tx("chatManage.signIn.task", {
            server: <ServerName>{server.name}</ServerName>,
          });
  const heading = !signIn
    ? t(title)
    : !starts
      ? t("chatManage.signIn.mcp")
      : server === null
        ? t("chatManage.signIn.ask")
        : tx("chatManage.signIn.askServer", {
            server: <ServerName>{server.name}</ServerName>,
          });
  const own = approval.requestedBy === engine.deviceId;
  const requested = t(
    channelRequest
      ? "chatManage.asked.channel"
      : approval.byBot
        ? own
          ? "chatManage.asked.botForYou"
          : "chatManage.asked.botForOther"
        : own
          ? "chatManage.asked.you"
          : "chatManage.asked.other",
  );
  // Of a sign-in, only who else asked is worth a line.
  const origin = channelRequest || !own ? requested : null;
  // The log tells of a success that this device's own answer did not reach.
  const shown = outcome?.kind === "result" && step !== "done" ? null : problem;

  const onApprove = (values: ManageValues) => {
    card.current?.focus();
    void flow
      .approve(
        values,
        engine.nodes.map(({ id }) => id),
      )
      .then((ran) => {
        if (ran) engine.refresh();
      });
  };
  const onDeny = () => {
    engine.decide(approval.approvalId, false);
    card.current?.focus();
  };

  const target =
    signIn && review !== null ? (
      <SignInTarget review={review} engine={engine} origin={origin} />
    ) : null;

  let status: string | null = null;
  if (decision !== null) {
    const here = decision.actorId === engine.deviceId;
    status = t(
      decision.expired
        ? "chatManage.decided.ended"
        : decision.approve
          ? here
            ? "chatManage.decided.approvedByYou"
            : "chatManage.decided.approvedByOther"
          : here
            ? "chatManage.decided.deniedByYou"
            : "chatManage.decided.deniedByOther",
    );
  }

  const body = (
    <>
      {deciding && !signIn && review !== null ? (
        <RequestDetails review={review} engine={engine} card={card} deciding />
      ) : null}
      {deciding && step === "loading" ? (
        <p role="status" className="text-sm text-muted-foreground">
          {t(
            review === null
              ? "chatManage.request.loading"
              : "chatManage.request.checking",
          )}
        </p>
      ) : null}
      {outcome?.kind === "error" && shown === null && step !== "done" ? (
        <p className="text-sm text-foreground">{manageFault(outcome.text)}</p>
      ) : null}
      {deciding ? (
        <Problem onRetry={step === "failed" && online ? flow.load : undefined}>
          {shown}
        </Problem>
      ) : decision === null || decision.approve ? (
        shown === null ? null : (
          <p role="alert" className="text-sm text-foreground">
            {shown}
          </p>
        )
      ) : null}
      {note === null ? null : <Caution>{note}</Caution>}
      {signIn ? (
        <SignInDecision
          view={view}
          online={decides}
          onApprove={() => {
            onApprove({});
          }}
          onDeny={onDeny}
        />
      ) : deciding ? (
        <DecisionForm
          // Its fields follow from the request, once that is known.
          key={review === null ? "unread" : "read"}
          view={view}
          online={decides}
          requested={requested}
          onApprove={onApprove}
          onDeny={onDeny}
        />
      ) : null}
      {follow === null ? null : (
        <FollowPanel follow={follow} flow={flow} engine={engine} />
      )}
      {op === "change_mcp_oauth" &&
      decision?.approve === true &&
      outcome === null &&
      !flow.approved ? (
        <p className="text-sm text-muted-foreground">
          {t("chatManage.signIn.elsewhere")}
        </p>
      ) : null}
    </>
  );
  return (
    <ApprovalFrame
      ref={card}
      title={heading}
      {...(resolved ? { task } : {})}
      tone={tone}
      icon={
        signIn || (starts && !clipped && tone === "quiet") ? (
          <PlugIcon />
        ) : undefined
      }
      action={
        phone && signIn && review !== null ? (
          <RequestDrawerButton
            review={review}
            engine={engine}
            card={card}
            variant="ghost"
            size="icon"
            aria-label={t("chatManage.request.details")}
            // Its icon ends with the text below, and its height, larger on
            // touch, does not move that text down.
            className="
              -my-2 -mr-2
              pointer-coarse:-my-4 pointer-coarse:-mr-4
            "
          >
            <Info aria-hidden="true" className="size-4" />
          </RequestDrawerButton>
        ) : undefined
      }
      summary={
        signIn ? (
          phone ? null : (
            target
          )
        ) : deciding ? (
          <>
            <p className="text-sm font-medium wrap-anywhere text-foreground">
              {text.label}
            </p>
            {text.scope === undefined ? null : (
              <p className="text-sm text-muted-foreground">{text.scope}</p>
            )}
          </>
        ) : null
      }
      footer={
        deciding ? null : review !== null ? (
          <RequestDetails
            review={review}
            engine={engine}
            card={card}
            deciding={false}
            attribution={
              status ??
              (clipped ? undefined : starts ? (origin ?? undefined) : requested)
            }
          />
        ) : (
          <p
            className={cn("text-xs text-muted-foreground", !clipped && "ml-8")}
          >
            {status ?? (clipped ? t("chatManage.decided.newer") : requested)}
          </p>
        )
      }
    >
      {signIn ? (
        <div
          // In line with the heading, or across the whole card on a phone.
          className={cn("flex min-w-0 flex-col gap-3", !phone && "ml-8")}
        >
          {phone ? target : null}
          {body}
        </div>
      ) : (
        body
      )}
    </ApprovalFrame>
  );
}
