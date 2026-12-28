import { LockKeyhole } from "lucide-react";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import {
  Button,
  Checkbox,
  Choice,
  CreationDialogContent,
  Dialog,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../ui";
import { useWide } from "../shell/useWide";
import { VaultError, vaultRequest, type Field, type Item } from "./api";
import {
  approveRequest,
  PasskeyError,
  passkeyStatus,
  supportsPasskeys,
  type PasskeyStatus,
} from "./Passkey";
import { SecretValueInput } from "./SecretRequestInput";
import { validOrigin } from "./schema";

const PATH = "/api/vault/requests";

interface Pending {
  readonly id: string;
  readonly session: number;
  readonly bot: number;
  readonly origin: string;
  readonly title: string;
  readonly fields: readonly (Field & { target: string })[];
  readonly items: readonly Item[];
  readonly item_id?: string | null;
  /** Only literal true on the wire may enable retention. */
  readonly allow_save: unknown;
}

// Keep the engine's ranking (fewest extra fields first). Never offer
// accounts from a separate search or the workspace overview.
function matchingItems(request: Pending) {
  return request.items.filter(
    (item) =>
      item.origin === request.origin &&
      item.bots.includes(request.bot) &&
      (!request.item_id || request.item_id === item.id) &&
      request.fields.every(({ id, kind }) =>
        item.fields.some((field) => field.id === id && field.kind === kind),
      ),
  );
}

// Immutable item IDs change with the revision. Recheck the entire review
// after a device prompt, which can suspend polling on a phone.
function reviewKey({ items, ...form }: Pending) {
  return JSON.stringify([form, items.map(({ id }) => id)]);
}

function pendingRequests(engineKey: string, signal: AbortSignal) {
  return vaultRequest<{ requests: Pending[] }>(
    engineKey,
    PATH,
    undefined,
    signal,
  );
}

interface Chat {
  readonly engineKey: string;
  readonly session: bigint;
  readonly bot: number;
  readonly name: string;
}

/** Only mounted for a visible, live private turn. No events or draft storage. */
export function SecretRequest({ engineKey, session, bot, name }: Chat) {
  const [loaded, setLoaded] = useState<{
    key: string;
    request: Pending;
    review: string;
    choices: readonly Item[];
  }>();
  const pending =
    loaded?.key === engineKey &&
    loaded.request.session === Number(session) &&
    loaded.request.bot === bot
      ? loaded
      : undefined;
  const closed = useRef<string | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    let timer: number;
    async function poll() {
      try {
        const { requests } = await pendingRequests(engineKey, signal);
        if (signal.aborted) return;
        const current = requests.find(
          (request) =>
            request.id !== closed.current &&
            request.session === Number(session) &&
            request.bot === bot &&
            request.origin !== "" &&
            validOrigin(request.origin),
        );
        if (!current) {
          setLoaded(undefined);
        } else {
          const review = reviewKey(current);
          setLoaded((before) =>
            before?.key === engineKey && before.review === review
              ? before
              : {
                  key: engineKey,
                  request: current,
                  review,
                  choices: matchingItems(current),
                },
          );
        }
      } catch (error) {
        if (signal.aborted) return;
        setLoaded(undefined);
        if (
          error instanceof VaultError &&
          [401, 403, 404].includes(error.status)
        )
          return;
      }
      timer = window.setTimeout(() => {
        void poll();
      }, 2000);
    }
    void poll();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [engineKey, session, bot]);
  if (!pending) return null;
  return (
    <RequestNotice
      key={pending.review}
      request={pending.request}
      choices={pending.choices}
      revision={pending.review}
      name={name}
      engineKey={engineKey}
      onDone={() => {
        closed.current = pending.request.id;
        setLoaded(undefined);
      }}
    />
  );
}

interface PromptProps {
  readonly choices: readonly Item[];
  readonly revision: string;
  readonly request: Pending;
  readonly engineKey: string;
  readonly name: string;
  readonly onDone: () => void;
}

function RequestNotice(props: PromptProps) {
  const [review, setReview] = useState(false);
  const { origin } = props.request;
  return (
    <div
      className="
        mx-auto mb-2 flex w-full thread-width min-w-0 items-center gap-2
        rounded-xl bg-muted p-2
      "
    >
      <LockKeyhole className="size-4 shrink-0" aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium" role="status">
          Secure form requested
        </p>
        <p dir="ltr" className="truncate text-xs text-muted-foreground">
          {origin}
        </p>
      </div>
      <Dialog open={review} onOpenChange={setReview}>
        <DialogTrigger asChild>
          <Button size="sm">Review form</Button>
        </DialogTrigger>
        {review && (
          <RequestForm
            {...props}
            onDismiss={() => {
              setReview(false);
            }}
          />
        )}
      </Dialog>
    </div>
  );
}

/** Closing the sheet drops all inputs. Only Cancel tells the engine to stop. */
function RequestForm({
  request,
  choices,
  revision,
  engineKey,
  name,
  onDone,
  onDismiss,
}: PromptProps & { readonly onDismiss: () => void }) {
  const wide = useWide();
  const destination = useId();
  const [itemId, setItemId] = useState("");
  const [status, setStatus] = useState<PasskeyStatus | "failed">();
  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    void passkeyStatus(engineKey, signal).then(
      (result: PasskeyStatus | null) => {
        if (!signal.aborted) setStatus(result ?? "failed");
      },
      () => {
        if (!signal.aborted) setStatus("failed");
      },
    );
    return () => {
      controller.abort();
    };
  }, [engineKey]);
  const enrolled =
    status !== undefined && status !== "failed" && status.origin !== null;
  const canApprove =
    status !== undefined &&
    status !== "failed" &&
    (status.origin === null ||
      (status.origin === window.location.origin && supportsPasskeys()));
  const [values, setValues] = useState<ReadonlyMap<string, string>>(
    () => new Map<string, string>(),
  );
  const [save, setSave] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const active = useRef<AbortController | null>(null);
  useLayoutEffect(
    () => () => {
      active.current?.abort();
    },
    [],
  );
  const manual = !request.item_id && itemId === "";
  const selected = choices.find((item) => item.id === itemId);
  const canSave =
    manual &&
    request.allow_save === true &&
    request.fields.some(({ kind }) => kind !== "otp");
  const complete = manual
    ? request.fields.every(({ id }) => values.get(id))
    : selected !== undefined;

  function choose(id: string) {
    setItemId(id);
    setValues(new Map<string, string>());
    setSave(false);
    setProblem("");
  }

  async function respond(action: "submit" | "cancel") {
    if (active.current || (action === "submit" && (!complete || !canApprove)))
      return;
    const controller = new AbortController();
    active.current = controller;
    const { signal } = controller;
    setBusy(true);
    setAttempt((current) => current + 1);
    choose("");
    try {
      const { id, origin } = request;
      if (action === "cancel") {
        await vaultRequest(engineKey, PATH, { id, action }, signal);
      } else {
        const choice = !manual
          ? { item_id: itemId, once: true as const }
          : canSave && save
            ? { save: true as const }
            : {};
        const passkey = await approveRequest(
          engineKey,
          { op: "approve", id, origin, ...choice },
          signal,
        );
        signal.throwIfAborted();
        if (enrolled && !passkey) throw new PasskeyError();
        if (passkey) {
          const { requests } = await pendingRequests(engineKey, signal);
          signal.throwIfAborted();
          const pending = requests.find((entry) => entry.id === id);
          if (!pending) {
            onDone();
            return;
          }
          if (reviewKey(pending) !== revision) {
            onDismiss();
            return;
          }
        }
        await vaultRequest(
          engineKey,
          PATH,
          {
            id,
            action,
            ...choice,
            passkey,
            ...(manual ? { values: Object.fromEntries(values) } : {}),
          },
          signal,
        );
      }
      if (!signal.aborted) onDone();
    } catch (error) {
      if (signal.aborted) return;
      if (
        error instanceof VaultError &&
        [401, 403, 404, 409, 410, 423].includes(error.status)
      ) {
        onDone();
        return;
      }
      active.current = null;
      setBusy(false);
      setProblem(
        error instanceof PasskeyError
          ? "Could not verify your passkey. Try a paired browser at the original croffle address."
          : "Could not complete this request. Check the form and try again.",
      );
    }
  }

  return (
    <CreationDialogContent wide={wide} onDismiss={onDismiss}>
      <DialogHeader>
        <DialogTitle>Review secure form</DialogTitle>
        <DialogDescription>
          Check every field before sending to{" "}
          <bdi dir="ltr" className="font-mono wrap-anywhere">
            {request.origin}
          </bdi>
          . The site receives your values, not the chat.
          {!canSave && manual ? " This allows one submission." : ""} If the
          browser stays signed in, the bot can act as you without asking when
          Computer use is on Auto.
        </DialogDescription>
      </DialogHeader>
      <form
        aria-busy={busy}
        autoComplete="off"
        className="flex min-w-0 flex-col gap-4"
        onSubmit={(event) => {
          // Enter in a field (including a mobile keyboard's Done) is not consent.
          event.preventDefault();
        }}
      >
        <div className="text-sm wrap-anywhere">
          <p>
            From <bdi className="font-medium">{name}</bdi>: “
            <bdi>{request.title}</bdi>”
          </p>
          <p className="text-muted-foreground">
            The bot supplied this title, labels and field targets.
          </p>
        </div>
        {!busy && choices.length > 0 && (
          <div
            className="flex flex-col gap-2"
            role="radiogroup"
            aria-label="Fill from"
          >
            <p className="text-sm font-medium">Accounts for this site</p>
            {choices.map((item, index) => (
              <Choice
                key={item.id}
                type="radio"
                name="source"
                label={<bdi>{item.name}</bdi>}
                detail={
                  index === 0
                    ? "Recommended · Exact site match"
                    : "Exact site match"
                }
                checked={item.id === itemId}
                onCheckedChange={() => {
                  choose(item.id);
                }}
              />
            ))}
            {!request.item_id && (
              <Choice
                type="radio"
                name="source"
                label="Enter manually"
                checked={manual}
                onCheckedChange={() => {
                  choose("");
                }}
              />
            )}
          </div>
        )}
        {busy ? (
          <p role="status" className="text-sm text-muted-foreground">
            Processing request…
          </p>
        ) : manual ? (
          request.fields.map((field) => (
            <SecretValueInput
              key={`${String(attempt)}:${field.id}`}
              field={field}
              target={field.target}
              value={values.get(field.id) ?? ""}
              required
              disabled={busy}
              onChange={(value) => {
                setValues((before) => new Map(before).set(field.id, value));
              }}
            />
          ))
        ) : selected ? (
          <ul className="flex flex-col gap-2 text-sm wrap-anywhere">
            {request.fields.map(({ id, label, target }) => (
              <li key={id}>
                <p>
                  Vault:{" "}
                  <bdi className="font-medium">
                    {selected.fields.find((field) => field.id === id)?.label}
                  </bdi>{" "}
                  (
                  <bdi dir="ltr" className="font-mono">
                    {id}
                  </bdi>
                  )
                </p>
                <p>
                  Requested as: <bdi>{label}</bdi>
                </p>
                <p>
                  Site field:{" "}
                  <bdi dir="ltr" className="font-mono">
                    {target}
                  </bdi>
                </p>
              </li>
            ))}
          </ul>
        ) : choices.length > 0 ? (
          <p className="text-sm">
            Select the requested account to review its fields.
          </p>
        ) : (
          <p role="alert" className="text-sm text-destructive">
            This Vault item is no longer available.
          </p>
        )}
        {!busy && canSave && (
          <Checkbox
            checked={save}
            onCheckedChange={setSave}
            disabled={busy}
            label={
              request.fields.some(({ kind }) => kind === "otp")
                ? "Save to Vault except one-time codes"
                : "Save to Vault"
            }
          />
        )}
        {problem && (
          <p role="alert" className="text-sm text-destructive">
            {problem}
          </p>
        )}
        <div
          id={destination}
          className="flex flex-col gap-1 rounded-lg bg-muted p-3"
        >
          <p
            dir="ltr"
            className="font-mono text-base font-semibold wrap-anywhere"
          >
            To: {request.origin}
          </p>
          {!busy && selected && (
            <p className="text-sm wrap-anywhere">
              Use <bdi className="font-medium">{selected.name}</bdi> for this
              request only. Existing permissions stay the same.
            </p>
          )}
          {status === undefined ? (
            <p role="status" className="text-sm">
              Checking passkey…
            </p>
          ) : status === "failed" ? (
            <p role="alert" className="text-sm text-destructive">
              Could not check your passkey. Close and reopen this form.
            </p>
          ) : (
            enrolled && (
              <p role="status" className="text-sm wrap-anywhere">
                <strong>Passkey required.</strong>{" "}
                {canApprove ? (
                  "Confirm with your device before croffle sends anything to the site."
                ) : (
                  <>
                    Use a paired browser that supports passkeys at{" "}
                    <bdi dir="ltr">{status.origin}</bdi>.
                  </>
                )}
              </p>
            )
          )}
        </div>
        <DialogFooter>
          <Button
            disabled={busy}
            variant="ghost"
            onClick={() => {
              void respond("cancel");
            }}
          >
            Cancel request
          </Button>
          <Button
            aria-describedby={destination}
            disabled={!complete || !canApprove || busy}
            onClick={() => {
              void respond("submit");
            }}
          >
            {selected || request.item_id ? "Use once" : "Submit to site"}
          </Button>
        </DialogFooter>
      </form>
    </CreationDialogContent>
  );
}
