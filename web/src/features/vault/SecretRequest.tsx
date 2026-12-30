import { LockKeyhole } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import { flushSync } from "react-dom";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { t, tx, useT, type PlainKey } from "../../i18n";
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
import { watch } from "../connection/changes";
import { HttpNote } from "../settings/HttpNote";
import { useWide } from "../shell/useWide";
import { VaultError, vaultRequest, type Field, type Item } from "./api";
import { SecretValueInput } from "./SecretRequestInput";
import { fieldLabel, liveKinds, providerName, validOrigin } from "./schema";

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
  /** The browser also submits a direct fill, once the answer confirms it. */
  readonly submits?: true;
  /** An approved login may also cover the next steps of this sign-in. */
  readonly next_steps?: true;
  readonly fields: readonly RequestedField[];
  readonly items: readonly Item[];
  readonly live_logins_unavailable?: boolean;
  readonly item_id?: string | null;
  /** The email or username the bot proposes, asked about before any lookup. */
  readonly account?: string;
  /** Only literal true on the wire may enable retention. */
  readonly allow_save: unknown;
}

function liveKind(item: Item) {
  return liveKinds.find((kind) => item.id.startsWith(`${kind}:`));
}

function sourceName(item: Item, say = t) {
  const kind = liveKind(item);
  return kind ? providerName(kind) : say("vault.title");
}

function compatible(request: Pending, item: Item) {
  return (
    (item.bots === null || item.bots.includes(request.bot)) &&
    request.fields.every(({ id, kind }) =>
      item.fields.some((field) => field.id === id && field.kind === kind),
    )
  );
}

// The engine's rule for a field that holds the account name.
function isUsername({ id, kind }: Field) {
  return (
    kind === "email" ||
    (kind === "text" &&
      ["username", "email", "user", "login"].includes(id.toLowerCase()))
  );
}

interface OtherLogins {
  readonly items: readonly Item[];
  readonly unavailable: boolean;
  /** More may follow: the engine holds a repeat of the search until then. */
  readonly loading?: boolean;
}

/** What the user approved: typed values or one listed login. */
interface Choice {
  readonly values?: Readonly<Record<string, string>>;
  readonly save?: true;
  readonly item_id?: string;
  readonly once?: true;
  readonly other_site?: string;
  readonly trust_site?: true;
  readonly next_steps?: true;
}

// How long Enter outside a field waits after a change of what it would
// confirm, or after typing that was still meant for the chat.
const PAUSE_MS = 700;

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
    RpcMethod.VAULT_REQUESTS_GET,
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

/** Only mounted for a visible chat's live turn. No events or draft storage. */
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
    // Remember presentation, not private input, across revisions and read errors.
    const seen = new Set<string>();
    let version = 0;
    let disabled = false;
    async function poll() {
      if (disabled) return;
      const own = ++version;
      try {
        const { requests } = await pendingRequests(engineKey, signal);
        if (signal.aborted || own !== version) return;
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
        if (signal.aborted || own !== version) return;
        setLoaded(undefined);
        disabled =
          error instanceof VaultError && [401, 403, 404].includes(error.status);
      }
    }
    const unwatch = watch(engineKey, [RpcMethod.VAULT_REQUESTS_GET], () => {
      void poll();
    });
    const resume = () => {
      if (document.visibilityState === "visible") void poll();
    };
    document.addEventListener("visibilitychange", resume);
    void poll();
    return () => {
      controller.abort();
      unwatch();
      document.removeEventListener("visibilitychange", resume);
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
        {t(props.request.direct ? "vault.request.fill" : "vault.request.form")}
      </p>
      <Dialog instant open={review} onOpenChange={setReview}>
        <DialogTrigger asChild>
          <Button size="sm">
            <LockKeyhole className="size-4" aria-hidden="true" />
            {t(
              props.request.direct
                ? "vault.request.fill.open"
                : "vault.request.form.open",
            )}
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
  const question = useId();
  const chosen = useId();
  const lasting = useId();
  const consequence = useId();
  const warning = useId();
  const direct = request.direct === true;
  const submits = direct && request.submits === true;
  const effect = direct ? ` ${consequence}` : "";
  const suggested = request.item_id ? undefined : request.account;
  const usernames =
    suggested === undefined ? [] : request.fields.filter(isUsername);
  const username = usernames.length === 1 ? usernames[0] : undefined;
  const hasLive = choices.some(liveKind);
  const [itemId, setItemId] = useState(() => {
    if (request.item_id || suggested !== undefined) return "";
    if (!hasLive) return "manual";
    return choices.length === 1 ? (choices[0]?.id ?? "") : "";
  });
  const [values, setValues] = useState<ReadonlyMap<string, string>>(
    () => new Map<string, string>(),
  );
  const [save, setSave] = useState(false);
  // "approved" is the lookup of the account the user just agreed to.
  const [other, setOther] = useState<
    OtherLogins | "approved" | "loading" | "search" | "error"
  >();
  const [query, setQuery] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const [trust, setTrust] = useState(false);
  const lookup = useRef<AbortController | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<readonly PlainKey[]>([]);
  const active = useRef<AbortController | null>(null);
  const browsing = other !== undefined;
  const panel = useRef<HTMLDivElement>(null);
  const form = useRef<HTMLFormElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const picker = useRef<HTMLButtonElement>(null);
  const consent = useRef<HTMLButtonElement>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const changed = useRef(0);
  useLayoutEffect(() => {
    changed.current = performance.now();
  }, [browsing, itemId, busy]);
  // Only the user's own press starts a search, so this never takes the focus
  // from the chat.
  useLayoutEffect(() => {
    if (browsing) search.current?.focus();
  }, [browsing]);
  useLayoutEffect(
    () => () => {
      active.current?.abort();
      lookup.current?.abort();
    },
    [],
  );
  const say = useT();
  const sources = useMemo(() => {
    const entry = { value: "manual", label: say("vault.request.manual") };
    if (suggested !== undefined) {
      return [
        { value: "", label: say("vault.request.chooseSaved"), disabled: true },
        ...choices.map((item) => ({
          value: item.id,
          label: `${sourceName(item, say)} · ${item.name}`,
        })),
      ];
    }
    if (!hasLive) {
      return [
        request.item_id
          ? { value: "", label: say("vault.request.source"), disabled: true }
          : entry,
        ...choices.map(({ id, name }, index) => ({
          value: id,
          label:
            index === 0 ? say("vault.request.recommended", { name }) : name,
        })),
      ];
    }
    return [
      { value: "", label: say("vault.request.chooseAccount"), disabled: true },
      ...choices.map((item) => ({
        value: item.id,
        label: `${sourceName(item, say)} · ${item.name}`,
      })),
      entry,
    ];
  }, [choices, hasLive, request.item_id, suggested, say]);
  const loading = other === "loading" || other === "approved";
  const results = typeof other === "object" ? other : undefined;
  const otherOptions = useMemo(() => {
    if (!results?.items.length) return;
    return [
      { value: "", label: say("vault.request.chooseLogin"), disabled: true },
      ...results.items.map((item) => ({
        value: item.id,
        label: `${sourceName(item, say)} · ${item.name}${item.origin ? ` · ${item.origin}` : ""}`,
      })),
    ];
  }, [results, say]);
  const asking = suggested !== undefined && !browsing && itemId === "";
  const manual = !browsing && !request.item_id && itemId === "manual";
  const selected = browsing
    ? results?.items.find((item) => item.id === itemId)
    : choices.find((item) => item.id === itemId);
  const foreign =
    browsing && selected !== undefined && selected.origin !== request.origin;
  // Never let consent here upgrade a saved item that asks each time.
  const canTrust =
    foreign &&
    (liveKind(selected) !== undefined || selected.approval === "auto");
  const trusting = canTrust && confirmed && trust;
  // Only a login the engine can use again without asking covers later steps.
  // An approved lookup stays covered until it submits or needs a new choice.
  const covers =
    direct &&
    request.next_steps === true &&
    (asking ||
      other === "approved" ||
      (selected !== undefined &&
        (liveKind(selected) !== undefined ||
          (!foreign && selected.approval === "auto"))));
  const coverage = covers ? { next_steps: true as const } : {};
  const canSave =
    manual &&
    request.allow_save === true &&
    request.fields.some(({ kind }) => kind !== "otp");
  const showDetails = !direct && (asking || manual || selected !== undefined);
  const complete = manual
    ? request.fields.every(({ id }) => values.get(id))
    : selected !== undefined && (!foreign || confirmed);

  function choose(id: string) {
    setItemId(id);
    if (id === "manual" && username && suggested !== undefined)
      setValues(new Map([[username.id, suggested]]));
    else if (values.size) setValues(new Map<string, string>());
    setSave(false);
    setConfirmed(false);
    setTrust(false);
    setProblem([]);
  }

  function closeSearch(id: string) {
    lookup.current?.abort();
    setOther(undefined);
    setQuery("");
    choose(id);
  }

  function resetPicker() {
    closeSearch(
      hasLive || request.item_id || suggested !== undefined ? "" : "manual",
    );
  }

  function inputs() {
    return [
      ...(form.current?.querySelectorAll<HTMLElement>(
        '[data-slot="input"], [data-slot="textarea"]',
      ) ?? []),
    ];
  }

  /** Picked in a list: the focus goes on to what is left to do. */
  function pick(id: string) {
    flushSync(() => {
      choose(id);
    });
    const next =
      id === "manual" ? inputs()[0] : (consent.current ?? primary.current);
    next?.focus();
  }

  /** Enter: the next field, else what the primary button does, if it can. */
  function goOn(from: EventTarget) {
    if (busy || loading) return;
    if (asking) {
      approve(suggested);
      return;
    }
    if (browsing && !otherOptions) {
      void loadOther(query);
      return;
    }
    const fields = manual ? inputs() : [];
    const at = fields.findIndex((input) => input === from);
    const following = at < 0 ? undefined : fields[at + 1];
    if (following) following.focus();
    else if (complete) submit();
    else if (manual)
      fields[request.fields.findIndex(({ id }) => !values.get(id))]?.focus();
    // Another site's login is confirmed with Space or a press, never by Enter.
    else (consent.current ?? picker.current)?.focus();
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const { target } = event;
    const now = performance.now();
    const loose = target === event.currentTarget;
    if (event.key !== "Enter" || composes(event.nativeEvent)) {
      if (loose) changed.current = now;
      return;
    }
    if (
      event.defaultPrevented ||
      !(target instanceof Element) ||
      target instanceof HTMLTextAreaElement
    )
      return;
    const early =
      now - changed.current < PAUSE_MS &&
      (loose ||
        target === primary.current ||
        (target === search.current && complete));
    const taken = loose || target.matches('input, [role="checkbox"]');
    // A held key would run on into the next step.
    const ignored = early || event.repeat;
    if (taken || ignored) event.preventDefault();
    if (loose && early) changed.current = now;
    if (taken && !ignored) goOn(target);
  }

  // Listing every login is slow, so wait for the user to type or press Search.
  function openSearch() {
    choose("");
    setQuery("");
    setOther("search");
  }

  function approve(account: string) {
    if (username && request.fields.length === 1) {
      void respond({ values: { [username.id]: account }, ...coverage });
    } else {
      setQuery(account);
      void loadOther(account, true);
    }
  }

  async function loadOther(text: string, approved = false) {
    if (request.item_id || loading) return;
    lookup.current?.abort();
    choose("");
    setOther(approved ? "approved" : "loading");
    const controller = new AbortController();
    lookup.current = controller;
    const { signal } = controller;
    const wanted = text.trim();
    function find() {
      return vaultRequest<OtherLogins>(
        engineKey,
        RpcMethod.VAULT_REQUESTS_CHANGE,
        {
          action: "other_logins",
          id: request.id,
          ...(wanted ? { query: wanted } : {}),
        },
        signal,
      );
    }
    // This site's own logins belong to a proposed account, or fill in for
    // matches that the card is missing.
    const own =
      suggested !== undefined || request.live_logins_unavailable === true;
    function usable(items: readonly Item[]) {
      return items.filter(
        (item) =>
          compatible(request, item) &&
          (liveKind(item)
            ? item.origin === "" || (own && item.origin === request.origin)
            : item.origin !== "" &&
              item.origin !== request.origin &&
              validOrigin(item.origin)),
      );
    }
    try {
      let answer = await find();
      while (!signal.aborted && answer.loading === true) {
        const items = usable(answer.items);
        // An approval waits for the whole list, and so does an empty one.
        if (!approved && items.length)
          setOther({ items, unavailable: false, loading: true });
        answer = await find();
      }
      if (signal.aborted) return;
      const { items, unavailable } = answer;
      const listed = usable(items);
      const sole =
        suggested !== undefined && listed.length === 1 ? listed[0] : undefined;
      // The user approved exactly this account at exactly this site. Anything
      // less certain stays a choice: only 1Password names end in a verified
      // username, Dashlane's end in the connection's name.
      if (
        approved &&
        !unavailable &&
        items.length === 1 &&
        sole &&
        liveKind(sole) === "op" &&
        sole.origin === request.origin &&
        sole.name.toLowerCase().endsWith(` · ${wanted.toLowerCase()}`)
      ) {
        // Coverage as shown when the user approved, before this lookup.
        void respond({ item_id: sole.id, once: true, ...coverage });
        return;
      }
      setOther({ unavailable, items: listed });
      if (sole) setItemId((current) => current || sole.id);
    } catch {
      if (signal.aborted) return;
      setOther((before) =>
        typeof before === "object"
          ? { items: before.items, unavailable: true }
          : "error",
      );
    }
  }

  function submit() {
    if (!complete) return;
    void respond(
      manual
        ? {
            values: Object.fromEntries(values),
            ...(canSave && save ? { save: true } : {}),
          }
        : {
            item_id: itemId,
            once: true,
            ...(foreign ? { other_site: request.origin } : {}),
            ...(trusting ? { trust_site: true } : {}),
            ...coverage,
          },
    );
  }

  /** Without a choice, cancels the request. */
  async function respond(choice?: Choice) {
    if (active.current) return;
    const controller = new AbortController();
    active.current = controller;
    const { signal } = controller;
    setBusy(true);
    setAttempt((current) => current + 1);
    resetPicker();
    try {
      const { id } = request;
      if (!choice) {
        await vaultRequest(
          engineKey,
          RpcMethod.VAULT_REQUESTS_CHANGE,
          { id, action: "cancel" },
          signal,
        );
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
        await vaultRequest(
          engineKey,
          RpcMethod.VAULT_REQUESTS_CHANGE,
          {
            id,
            action: "submit",
            ...choice,
            ...(direct ? { direct: true } : {}),
            ...(submits ? { submits: true } : {}),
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
      if (!choice) {
        setProblem(["vault.request.problem.cancel"]);
        return;
      }
      const unconfirmed = direct
        ? "vault.request.problem.fill"
        : "vault.request.problem.submit";
      setProblem(
        choice.trust_site
          ? [unconfirmed, "vault.request.problem.trust"]
          : [unconfirmed],
      );
    }
  }

  const exact = results?.items.filter((item) => item.origin === request.origin);
  const heading =
    suggested !== undefined && !results?.items.length
      ? "vault.request.find"
      : !exact?.length
        ? "vault.request.logins.other"
        : exact.length === results?.items.length
          ? "vault.request.logins.this"
          : "vault.request.logins.both";

  return (
    <CreationDialogContent
      ref={panel}
      wide={wide}
      onDismiss={onDismiss}
      onKeyDown={onKeyDown}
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
        ref={form}
        aria-busy={busy}
        autoComplete="off"
        className="flex min-w-0 flex-col gap-2 vault-fields"
        onSubmit={(event) => {
          // Never load a page. Enter goes through onKeyDown above.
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
              {t("vault.request.missing")}
              {!request.item_id && ` ${t("vault.request.missing.search")}`}
            </p>
          )}
          {!busy && asking && (
            <div className="wrap-anywhere">
              <p id={question} className="text-lg font-medium">
                {tx("vault.request.signInAs", {
                  account: <bdi>{suggested}</bdi>,
                })}
              </p>
              <p className="text-sm text-muted-foreground">
                {tx("vault.request.suggestedBy", { bot: <bdi>{name}</bdi> })}
              </p>
            </div>
          )}
          {!busy &&
            !browsing &&
            !(suggested && manual) &&
            choices.length > 0 && (
              <SettingsSelect
                ref={picker}
                aria-label={t("vault.request.source")}
                mobileField
                options={sources}
                value={itemId}
                onValueChange={pick}
              />
            )}
          {!busy && suggested !== undefined && (
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="secondary"
                onClick={asking ? openSearch : resetPicker}
              >
                {t(
                  asking
                    ? "vault.request.otherAccount"
                    : "vault.request.backToSuggested",
                )}
              </Button>
              {!manual && (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    closeSearch("manual");
                  }}
                >
                  {t("vault.request.manual")}
                </Button>
              )}
            </div>
          )}
          {!busy && !request.item_id && suggested === undefined && (
            <Button
              className="max-w-full self-start wrap-anywhere whitespace-normal"
              size="sm"
              variant="secondary"
              onClick={browsing ? resetPicker : openSearch}
            >
              {t(
                browsing
                  ? choices.length
                    ? "vault.request.backToMatches"
                    : "vault.request.backToManual"
                  : "vault.request.otherSites",
              )}
            </Button>
          )}
          {!busy && browsing && (
            <>
              <p className="text-sm font-medium">{t(heading)}</p>
              <div className="flex items-center gap-2">
                <Input
                  ref={search}
                  type="search"
                  enterKeyHint={otherOptions ? "go" : "search"}
                  aria-label={t(
                    suggested === undefined
                      ? "vault.request.search.other"
                      : "vault.request.search",
                  )}
                  placeholder={t("vault.request.search.hint")}
                  autoCapitalize="none"
                  autoCorrect="off"
                  spellCheck={false}
                  value={query}
                  // Not disabled: the focus stays, so that Enter goes on.
                  readOnly={other === "approved"}
                  onChange={(event) => {
                    lookup.current?.abort();
                    choose("");
                    setQuery(event.currentTarget.value);
                    setOther("search");
                  }}
                />
                <Button
                  variant={otherOptions ? "secondary" : "default"}
                  disabled={loading}
                  onClick={() => {
                    // Disabling the button would drop the focus.
                    panel.current?.focus({ preventScroll: true });
                    void loadOther(query);
                  }}
                >
                  {t("vault.search")}
                </Button>
              </div>
              {loading && (
                <p role="status" className="text-sm text-muted-foreground">
                  {t(
                    other === "approved"
                      ? "vault.request.looking.one"
                      : "vault.request.looking",
                  )}
                </p>
              )}
              {other === "error" && (
                <p role="alert" className="text-sm text-destructive">
                  {t(
                    suggested === undefined
                      ? "vault.request.lookup.otherFailed"
                      : "vault.request.lookup.failed",
                  )}
                </p>
              )}
              {results && !otherOptions && !results.unavailable && (
                <p
                  role="status"
                  className="text-sm wrap-anywhere text-muted-foreground"
                >
                  {suggested !== undefined && query.trim()
                    ? tx("vault.request.none.query", {
                        query: <bdi>{query.trim()}</bdi>,
                      })
                    : t("vault.request.none")}
                  {suggested !== undefined &&
                    ` ${t("vault.request.none.hint")}`}
                </p>
              )}
              {results?.loading && (
                <p role="status" className="text-sm text-muted-foreground">
                  {t("vault.request.stillLoading")}
                </p>
              )}
              {results &&
                otherOptions &&
                !results.loading &&
                !results.unavailable && (
                  <p role="status" className="sr-only">
                    {t("vault.request.found", { count: results.items.length })}
                  </p>
                )}
              {results?.unavailable && (
                <p role="status" className="text-sm text-warning">
                  {t("vault.request.missing")}{" "}
                  {t(
                    otherOptions
                      ? "vault.request.missing.specific"
                      : "vault.request.missing.byName",
                  )}
                </p>
              )}
              {otherOptions && (
                <SettingsSelect
                  ref={picker}
                  aria-label={t(
                    suggested === undefined
                      ? "vault.request.results.other"
                      : "vault.request.results",
                  )}
                  mobileField
                  options={otherOptions}
                  value={itemId}
                  onValueChange={pick}
                />
              )}
            </>
          )}
          {!busy && selected && (
            <bdi
              id={chosen}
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
          {!busy && foreign && (
            <p
              id={warning}
              dir="ltr"
              className="text-sm font-medium wrap-anywhere text-warning"
            >
              {selected.origin
                ? tx("vault.request.foreign", {
                    site: <bdi className="font-mono">{selected.origin}</bdi>,
                  })
                : t("vault.request.foreign.unknown")}
            </p>
          )}
          {!busy && direct && (
            <div id={consequence} className="text-sm wrap-anywhere">
              {covers && <p>{t("vault.request.nextSteps")}</p>}
              <FieldMapping fields={request.fields} selected={selected} />
            </div>
          )}
          {!busy && manual && <HttpNote />}
          {busy ? (
            <p role="status" className="text-sm text-muted-foreground">
              {t("vault.request.processing")}
            </p>
          ) : manual ? (
            request.fields.map((field, index) => (
              <SecretValueInput
                key={`${String(attempt)}:${field.id}`}
                field={field}
                // An account name is no secret, unless the page hides it too.
                requested={
                  !isUsername(field) || field.input_type === "password"
                }
                enterKeyHint={index < request.fields.length - 1 ? "next" : "go"}
                value={values.get(field.id) ?? ""}
                required
                disabled={busy}
                onChange={(value) => {
                  setValues((before) => new Map(before).set(field.id, value));
                }}
              />
            ))
          ) : !browsing && !asking && choices.length === 0 ? (
            <p role="alert" className="text-sm text-destructive">
              {t("vault.request.unavailable")}
            </p>
          ) : null}
          {!busy && (canSave || showDetails) && (
            <div className="flex flex-wrap items-center justify-between gap-x-3">
              {canSave && (
                <Checkbox
                  checked={save}
                  onCheckedChange={setSave}
                  disabled={busy}
                  label={t(
                    request.fields.some(({ kind }) => kind === "otp")
                      ? "vault.request.save.noCodes"
                      : "vault.request.save",
                  )}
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
                    {t("vault.request.details")}
                  </summary>
                  <FieldMapping fields={request.fields} selected={selected} />
                </details>
              )}
            </div>
          )}
          {!busy && foreign && (
            <Checkbox
              ref={consent}
              checked={confirmed}
              onCheckedChange={(checked) => {
                setConfirmed(checked);
                setTrust(false);
              }}
              aria-describedby={`${chosen} ${warning}`}
              label={t("vault.request.foreign.confirm", {
                site: request.origin,
              })}
              className="wrap-anywhere"
            />
          )}
          {!busy && canTrust && (
            <div className="flex flex-col text-sm wrap-anywhere">
              <Checkbox
                checked={trust}
                disabled={!confirmed}
                onCheckedChange={setTrust}
                aria-describedby={`${chosen} ${lasting}`}
                label={t("vault.request.trust")}
                className="self-start"
              />
              <p id={lasting} className="text-muted-foreground">
                {t("vault.request.trust.hint")}
              </p>
            </div>
          )}
          {problem.length > 0 && (
            <p role="alert" className="text-sm text-destructive">
              {problem.map((key) => t(key)).join(" ")}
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
              void respond();
            }}
          >
            {t("vault.request.cancel")}
          </Button>
          {asking && !busy ? (
            // Its own element, so a second press can't reach the submit button.
            <Button
              key="ask"
              aria-describedby={`${destination} ${question}${effect}`}
              onClick={() => {
                approve(suggested);
              }}
            >
              {t("vault.request.useAccount")}
            </Button>
          ) : (
            <Button
              key="submit"
              ref={primary}
              aria-describedby={
                selected
                  ? `${destination} ${chosen}${effect}${foreign ? ` ${warning}` : ""}${trusting ? ` ${lasting}` : ""}`
                  : manual && !busy
                    ? `${destination}${effect}`
                    : destination
              }
              disabled={!complete || busy}
              onClick={submit}
            >
              {t(
                trusting
                  ? submits
                    ? "vault.request.submit.signInTrust"
                    : direct
                      ? "vault.request.submit.fillTrust"
                      : "vault.request.submit.trust"
                  : submits
                    ? "vault.request.submit.signIn"
                    : direct
                      ? "vault.request.submit.fill"
                      : manual
                        ? "vault.request.submit.site"
                        : "vault.request.submit.once",
              )}
            </Button>
          )}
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
              {source ? fieldLabel(source) : label}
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
            <span className="sr-only">{t("vault.request.details.to")}</span>{" "}
            <bdi dir="ltr" className="font-mono">
              {input_type
                ? `#${target.slice("@fill:".length)} · ${input_type}`
                : target}
            </bdi>
            {input_name && (
              <>
                <span className="text-muted-foreground">
                  {` · ${t("vault.request.details.name")} `}
                </span>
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
                  {t("vault.request.details.visiblePassword")}
                </span>
              ) : (
                <span className="text-muted-foreground">
                  {` · ${t("vault.request.details.unmasked")}`}
                </span>
              ))}
          </li>
        );
      })}
    </ul>
  );
}
