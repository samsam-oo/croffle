import { LockKeyhole } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import {
  Button,
  Checkbox,
  composes,
  CreationDialogContent,
  Dialog,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Input,
  SettingsSelect,
} from "../../ui";
import { HttpNote } from "../settings/HttpNote";
import { useWide } from "../shell/useWide";
import { VaultError, vaultRequest, type Field, type Item } from "./api";
import { SecretValueInput } from "./SecretRequestInput";
import { liveKinds, providerName, validOrigin } from "./schema";

const PATH = "/api/vault/requests";

interface RequestedField extends Field {
  readonly target: string;
  readonly input_type?: string;
  readonly input_name?: string;
}

interface Pending {
  readonly id: string;
  readonly session: number;
  readonly bot: number;
  readonly origin: string;
  readonly title: string;
  readonly direct?: true;
  readonly fields: readonly RequestedField[];
  readonly items: readonly Item[];
  readonly live_logins_unavailable?: boolean;
  readonly item_id?: string | null;
  /** Only literal true on the wire may enable retention. */
  readonly allow_save: unknown;
}

function liveKind(item: Item) {
  return liveKinds.find((kind) => item.id.startsWith(`${kind}:`));
}

function sourceName(item: Item) {
  const kind = liveKind(item);
  return kind ? providerName(kind) : "Vault";
}

function compatible(request: Pending, item: Item) {
  return (
    item.bots.includes(request.bot) &&
    request.fields.every(({ id, kind }) =>
      item.fields.some((field) => field.id === id && field.kind === kind),
    )
  );
}

interface OtherLogins {
  readonly items: readonly Item[];
  readonly unavailable: boolean;
}

// Keep the engine's ranking. Only the paired, request-scoped lookup can
// supply nonmatches; never mix them into the ordinary picker.
function matchingItems(request: Pending) {
  return request.items.filter(
    (item) =>
      item.origin === request.origin &&
      (!request.item_id || (!liveKind(item) && request.item_id === item.id)) &&
      compatible(request, item),
  );
}

// Immutable item IDs change with the revision. A changed form or account
// list invalidates the review, including any typed values and save consent.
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
    initiallyOpen: boolean;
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
    // Remember presentation, not private input, across revisions and poll errors.
    const seen = new Set<string>();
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
          const initiallyOpen = !seen.has(current.id);
          seen.add(current.id);
          setLoaded((before) =>
            before?.key === engineKey && before.review === review
              ? before
              : {
                  key: engineKey,
                  request: current,
                  review,
                  initiallyOpen,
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
      initiallyOpen={pending.initiallyOpen}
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

function RequestNotice({
  initiallyOpen,
  ...props
}: PromptProps & { readonly initiallyOpen: boolean }) {
  const [review, setReview] = useState(initiallyOpen);
  return (
    <div className="mx-auto mb-2 w-full thread-width">
      <p className="sr-only" role="status">
        {props.request.direct ? "Page fill requested" : "Secure form requested"}
      </p>
      <Dialog open={review} onOpenChange={setReview}>
        <DialogTrigger asChild>
          <Button size="sm">
            <LockKeyhole className="size-4" aria-hidden="true" />
            {props.request.direct ? "Review fill" : "Open form"}
          </Button>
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
  const account = useId();
  const lasting = useId();
  const consequence = useId();
  const warning = useId();
  const direct = request.direct === true;
  const hasLive = choices.some(liveKind);
  const [itemId, setItemId] = useState(() => {
    if (request.item_id) return "";
    if (!hasLive) return "manual";
    return choices.length === 1 ? (choices[0]?.id ?? "") : "";
  });
  const [values, setValues] = useState<ReadonlyMap<string, string>>(
    () => new Map<string, string>(),
  );
  const [save, setSave] = useState(false);
  const [other, setOther] = useState<
    OtherLogins | "loading" | "search" | "error"
  >();
  const [query, setQuery] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const [trust, setTrust] = useState(false);
  const lookup = useRef<AbortController | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const active = useRef<AbortController | null>(null);
  useLayoutEffect(
    () => () => {
      active.current?.abort();
      lookup.current?.abort();
    },
    [],
  );
  const sources = useMemo(() => {
    const entry = { value: "manual", label: "Enter manually" };
    if (!hasLive) {
      return [
        request.item_id
          ? { value: "", label: "Fill from", disabled: true }
          : entry,
        ...choices.map(({ id, name }, index) => ({
          value: id,
          label: index === 0 ? `${name} (Recommended)` : name,
        })),
      ];
    }
    return [
      { value: "", label: "Choose an account", disabled: true },
      ...choices.map((item) => ({
        value: item.id,
        label: `${sourceName(item)} · ${item.name}`,
      })),
      entry,
    ];
  }, [choices, hasLive, request.item_id]);
  const browsing = other !== undefined;
  const results = typeof other === "object" ? other : undefined;
  const otherOptions = useMemo(() => {
    if (!results?.items.length) return;
    return [
      { value: "", label: "Choose a login", disabled: true },
      ...results.items.map((item) => ({
        value: item.id,
        label: `${sourceName(item)} · ${item.name}${item.origin ? ` · ${item.origin}` : ""}`,
      })),
    ];
  }, [results]);
  const manual = !browsing && !request.item_id && itemId === "manual";
  const selected = browsing
    ? results?.items.find((item) => item.id === itemId)
    : choices.find((item) => item.id === itemId);
  // Never let consent here upgrade a saved item that asks each time.
  const canTrust =
    browsing &&
    selected !== undefined &&
    (liveKind(selected) !== undefined || selected.approval === "auto");
  const trusting = canTrust && confirmed && trust;
  const canSave =
    manual &&
    request.allow_save === true &&
    request.fields.some(({ kind }) => kind !== "otp");
  const showDetails = !direct && (manual || selected !== undefined);
  const complete = manual
    ? request.fields.every(({ id }) => values.get(id))
    : selected !== undefined && (!browsing || confirmed);

  function choose(id: string) {
    setItemId(id);
    if (values.size) setValues(new Map<string, string>());
    setSave(false);
    setConfirmed(false);
    setTrust(false);
    setProblem("");
  }

  function resetPicker() {
    lookup.current?.abort();
    setOther(undefined);
    setQuery("");
    choose(hasLive || request.item_id ? "" : "manual");
  }

  async function loadOther() {
    if (request.item_id || other === "loading") return;
    choose("");
    setOther("loading");
    const controller = new AbortController();
    lookup.current = controller;
    const { signal } = controller;
    const search = query.trim();
    try {
      const { items, unavailable } = await vaultRequest<OtherLogins>(
        engineKey,
        PATH,
        {
          action: "other_logins",
          id: request.id,
          ...(search ? { query: search } : {}),
        },
        signal,
      );
      if (signal.aborted) return;
      setOther({
        unavailable,
        items: items.filter(
          (item) =>
            compatible(request, item) &&
            (liveKind(item)
              ? item.origin === ""
              : item.origin !== "" &&
                item.origin !== request.origin &&
                validOrigin(item.origin)),
        ),
      });
    } catch {
      if (!signal.aborted) setOther("error");
    }
  }

  async function respond(action: "submit" | "cancel") {
    if (active.current || (action === "submit" && !complete)) return;
    const controller = new AbortController();
    active.current = controller;
    const { signal } = controller;
    setBusy(true);
    setAttempt((current) => current + 1);
    resetPicker();
    try {
      const { id } = request;
      if (action === "cancel") {
        await vaultRequest(engineKey, PATH, { id, action }, signal);
      } else {
        // Lock, revocation or another device's decision may have overtaken
        // the last poll. Recheck before sending any private input.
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
        const choice = manual
          ? {
              values: Object.fromEntries(values),
              ...(canSave && save ? { save: true } : {}),
            }
          : {
              item_id: itemId,
              once: true,
              ...(browsing ? { other_site: request.origin } : {}),
              ...(trusting ? { trust_site: true } : {}),
            };
        await vaultRequest(
          engineKey,
          PATH,
          { id, action, ...choice, ...(direct ? { direct: true } : {}) },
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
      if (action === "cancel") {
        setProblem("Couldn’t cancel. Try again.");
        return;
      }
      const unconfirmed = direct
        ? "Fill unconfirmed. Check the page before retrying."
        : "Submission unconfirmed. Check the site before retrying.";
      setProblem(
        trusting
          ? `${unconfirmed} Trust may be saved. Check Settings → Vault → Trusted sites.`
          : unconfirmed,
      );
    }
  }

  return (
    <CreationDialogContent
      wide={wide}
      onDismiss={onDismiss}
      onOpenAutoFocus={(event) => {
        // Don't redirect typing from chat into a secret field or an action.
        if (event.currentTarget instanceof HTMLElement) {
          event.preventDefault();
          event.currentTarget.focus({ preventScroll: true });
        }
      }}
    >
      <DialogHeader className="wrap-anywhere">
        <DialogTitle>
          <bdi>{request.title}</bdi>
        </DialogTitle>
        <DialogDescription
          dir="ltr"
          className="flex flex-wrap items-center gap-x-2 gap-y-1"
        >
          <bdi>{name}</bdi>
          <span
            className="
              flex min-w-0 items-start gap-1 font-mono font-semibold
              text-foreground
            "
          >
            <LockKeyhole
              className="mt-0.5 size-4 shrink-0"
              aria-hidden="true"
            />
            <bdi id={destination} dir="ltr">
              {request.origin}
            </bdi>
          </span>
        </DialogDescription>
      </DialogHeader>
      <form
        aria-busy={busy}
        autoComplete="off"
        className="flex min-w-0 flex-col gap-2 vault-fields"
        onSubmit={(event) => {
          // Enter in a field (including a mobile keyboard's Done) is not consent.
          event.preventDefault();
        }}
      >
        <div
          className="
            flex min-w-0 flex-col gap-2
            phone-stage:**:scroll-mb-16
          "
        >
          {!busy && !browsing && request.live_logins_unavailable === true && (
            <p role="status" className="text-sm text-muted-foreground">
              Couldn’t check all connected accounts.
            </p>
          )}
          {!busy && !browsing && choices.length > 0 && (
            <SettingsSelect
              aria-label="Fill from"
              mobileField
              options={sources}
              value={itemId}
              onValueChange={choose}
            />
          )}
          {!busy && !request.item_id && (
            <Button
              className="max-w-full self-start wrap-anywhere whitespace-normal"
              size="sm"
              variant="secondary"
              onClick={() => {
                if (browsing) resetPicker();
                else void loadOther();
              }}
            >
              {browsing
                ? choices.length
                  ? "Back to matches or manual entry"
                  : "Back to manual entry"
                : "Choose from other sites"}
            </Button>
          )}
          {!busy && browsing && (
            <>
              <p className="text-sm font-medium">Logins from other sites</p>
              <div className="flex items-center gap-2">
                <Input
                  type="search"
                  enterKeyHint="search"
                  aria-label="Search other logins"
                  placeholder="Name or username"
                  autoCapitalize="none"
                  autoCorrect="off"
                  spellCheck={false}
                  value={query}
                  disabled={other === "loading"}
                  onChange={(event) => {
                    choose("");
                    setQuery(event.currentTarget.value);
                    setOther("search");
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && !composes(event.nativeEvent)) {
                      event.preventDefault();
                      void loadOther();
                    }
                  }}
                />
                <Button
                  variant={otherOptions ? "secondary" : "default"}
                  disabled={other === "loading"}
                  onClick={() => {
                    void loadOther();
                  }}
                >
                  Search
                </Button>
              </div>
              {other === "loading" && (
                <p role="status" className="text-sm text-muted-foreground">
                  Looking for logins from other sites…
                </p>
              )}
              {other === "error" && (
                <p role="alert" className="text-sm text-destructive">
                  Couldn’t load other logins. Search again to retry.
                </p>
              )}
              {results?.unavailable && (
                <p role="status" className="text-sm text-warning">
                  Some logins may be missing. Try a more specific search.
                </p>
              )}
              {otherOptions && (
                <SettingsSelect
                  aria-label="Other logins"
                  mobileField
                  options={otherOptions}
                  value={itemId}
                  onValueChange={choose}
                />
              )}
              {results && !otherOptions && !results.unavailable && (
                <p role="status" className="text-sm text-muted-foreground">
                  No compatible logins found.
                </p>
              )}
            </>
          )}
          {!busy && selected && (
            <bdi
              id={account}
              hidden={!browsing}
              className="
                text-sm font-medium wrap-anywhere
                max-lg:sr-only
              "
            >
              {(hasLive || browsing) && `${sourceName(selected)} · `}
              {selected.name}
            </bdi>
          )}
          {!busy && browsing && selected && (
            <div id={warning} dir="ltr" className="text-sm wrap-anywhere">
              <p className="font-medium text-warning">
                {selected.origin ? (
                  <>
                    Saved for <bdi className="font-mono">{selected.origin}</bdi>
                    , not this site.
                  </>
                ) : (
                  "This login has a different site or no site listed."
                )}
              </p>
              <p>Only continue if you trust the destination with this login.</p>
            </div>
          )}
          {!busy && direct && (
            <div id={consequence} className="text-sm wrap-anywhere">
              <p>
                This fills the fields without submitting. Site scripts can read
                the values immediately.
              </p>
              <FieldMapping fields={request.fields} selected={selected} />
              <p className="text-muted-foreground">
                The bot can act as you while signed in.
              </p>
            </div>
          )}
          {!busy && manual && <HttpNote />}
          {busy ? (
            <p role="status" className="text-sm text-muted-foreground">
              Processing…
            </p>
          ) : manual ? (
            request.fields.map((field) => (
              <SecretValueInput
                key={`${String(attempt)}:${field.id}`}
                field={field}
                requested
                value={values.get(field.id) ?? ""}
                required
                disabled={busy}
                onChange={(value) => {
                  setValues((before) => new Map(before).set(field.id, value));
                }}
              />
            ))
          ) : !browsing && choices.length === 0 ? (
            <p role="alert" className="text-sm text-destructive">
              Vault item unavailable.
            </p>
          ) : null}
          {!busy && (canSave || showDetails) && (
            <div className="flex flex-wrap items-center justify-between gap-x-3">
              {canSave && (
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
              {showDetails && (
                <details
                  className="
                    min-w-0 text-sm wrap-anywhere
                    open:w-full
                  "
                >
                  <summary
                    className="
                      cursor-pointer rounded-md py-1 text-muted-foreground
                      focus-visible:outline-2 focus-visible:outline-ring
                      pointer-coarse:py-3
                    "
                  >
                    Field details
                  </summary>
                  <p id={consequence}>
                    The bot can act as you while signed in.
                  </p>
                  <FieldMapping fields={request.fields} selected={selected} />
                </details>
              )}
            </div>
          )}
          {!busy && browsing && selected && (
            <Checkbox
              checked={confirmed}
              onCheckedChange={(checked) => {
                setConfirmed(checked);
                setTrust(false);
              }}
              aria-describedby={`${account} ${warning}`}
              label={`Use this login now at ${request.origin}`}
              className="wrap-anywhere"
            />
          )}
          {!busy && canTrust && (
            <div className="flex flex-col text-sm wrap-anywhere">
              <Checkbox
                checked={trust}
                disabled={!confirmed}
                onCheckedChange={setTrust}
                aria-describedby={`${account} ${lasting}`}
                label="Trust this site for this login"
                className="self-start"
              />
              <p id={lasting} className="text-muted-foreground">
                Optional. With Computer use on Auto, <bdi>{name}</bdi> can use
                this login at <bdi dir="ltr">{request.origin}</bdi> later
                without asking. This covers any compatible field, including
                passwords and one-time codes, not just those requested now.
                Revoke in Settings → Vault.
              </p>
            </div>
          )}
          {problem && (
            <p role="alert" className="text-sm text-destructive">
              {problem}
            </p>
          )}
        </div>
        <DialogFooter
          className="
            flex-row flex-wrap justify-end
            phone-stage:sheet-footer-inset phone-stage:sticky
            phone-stage:bottom-0 phone-stage:z-sticky
            phone-stage:bg-surface-raised phone-stage:pt-1
          "
        >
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
            aria-describedby={
              selected
                ? `${destination} ${account} ${consequence}${browsing ? ` ${warning}` : ""}${trusting ? ` ${lasting}` : ""}`
                : manual && !busy
                  ? `${destination} ${consequence}`
                  : destination
            }
            disabled={!complete || busy}
            onClick={() => {
              void respond("submit");
            }}
          >
            {trusting
              ? direct
                ? "Fill and trust"
                : "Submit and trust"
              : direct
                ? "Fill once"
                : manual
                  ? "Submit to site"
                  : "Submit once"}
          </Button>
        </DialogFooter>
      </form>
    </CreationDialogContent>
  );
}

function FieldMapping({
  fields,
  selected,
}: {
  fields: Pending["fields"];
  selected: Item | undefined;
}) {
  return (
    <ul className="flex flex-col gap-1 py-1" dir="ltr">
      {fields.map((field) => {
        const { id, label, target, input_type, input_name } = field;
        const source = selected?.fields.find((entry) => entry.id === id);
        const from = source?.label ?? label;
        const showId =
          source &&
          id !== (input_name ?? target) &&
          id.toLowerCase() !== from.toLowerCase();
        const showRequest =
          source &&
          !input_type &&
          label.toLowerCase() !== from.toLowerCase() &&
          label.toLowerCase() !== target.toLowerCase();
        return (
          <li key={id}>
            <bdi className="font-medium" title={source?.id}>
              {from}
            </bdi>
            {showId && (
              <span className="text-muted-foreground">
                {" "}
                (
                <bdi dir="ltr" className="font-mono">
                  {id}
                </bdi>
                )
              </span>
            )}{" "}
            <span aria-hidden="true" className="text-muted-foreground">
              →
            </span>
            <span className="sr-only">to site field</span>{" "}
            <bdi dir="ltr" className="font-mono">
              {input_type
                ? `#${target.slice("@fill:".length)} · ${input_type}`
                : target}
            </bdi>
            {input_name && (
              <>
                <span className="text-muted-foreground"> · name: </span>
                <bdi dir="ltr" className="font-mono">
                  {input_name}
                </bdi>
              </>
            )}
            {showRequest && (
              <span className="text-muted-foreground">
                {" "}
                (<bdi>{label}</bdi>)
              </span>
            )}
            {input_type &&
              input_type !== "password" &&
              (field.kind === "password" ? (
                <span className="block font-medium text-warning">
                  Your password will be visible on the page.
                </span>
              ) : (
                <span className="text-muted-foreground"> · Unmasked</span>
              ))}
          </li>
        );
      })}
    </ul>
  );
}
